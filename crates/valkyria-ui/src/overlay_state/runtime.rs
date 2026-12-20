//! Live overlay mode, input, server rules and transient effects.
use super::{KeybindSlot, ModCategory, ModId, OverlayStore, OverlayTelemetry};
use std::collections::VecDeque;
use std::path::Path;

/// Interactive overlay display mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OverlayMode {
    #[default]
    Closed,
    Menu,
    HudEditor,
}

/// Sidebar navigation pages in the Mod Menu.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OverlayPage {
    #[default]
    Mods,
    Profiles,
    Keybinds,
    Preferences,
}

/// Active magnetic snap guide line displayed during HUD editor dragging.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SnapGuide {
    pub vertical: bool,
    pub pos_px: f32,
}

/// Active HUD widget drag state.
#[derive(Clone, Copy, Debug)]
pub struct HudDragState {
    pub id: ModId,
    pub grab_off_x: f32,
    pub grab_off_y: f32,
}

/// Active slider drag target inside Mod Settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SliderTarget {
    Fine(crate::details::Field),
    Adjust(crate::customization::Adjustment),
    Scale,
    BgOpacity,
    CrosshairSize,
    CrosshairGap,
    ZoomFactor,
    ItemSpinSpeed,
    ParticleScale,
    EffectStrength,
    GlintSpeed,
    OutlineWidth,
    FillOpacity,
}

/// Complete live runtime controller for the native PvP overlay.
#[derive(Clone, Debug)]
pub struct OverlayRuntime {
    pub sky_action: Option<crate::customization::SkyAction>,
    pub sky_status: String,
    pub sky_preview: Option<u64>,
    pub store: OverlayStore,
    pub ram: Option<crate::overlay_ui::RamEditor>,
    pub(crate) launcher_theme: crate::menus::TitleTheme,
    pub mode: OverlayMode,
    pub page: OverlayPage,
    pub category: ModCategory,
    pub active_mod_settings: Option<ModId>,
    pub studio: crate::overlay_ui::Studio,
    pub counter_query: String,
    pub counter_page: usize,
    pub search_query: String,
    pub search_focused: bool,
    pub scroll_y: f32,
    pub grid_return_y: f32,
    pub native_selected: ModId,
    pub(crate) dragging_glass: bool,
    pub(crate) keyboard_mod: Option<ModId>,
    pub hud_library: Option<crate::overlay_ui::HudLibrary>,
    pub(crate) editor_settings: bool,
    pub editing_selected: Option<ModId>,
    pub dragging_hud: Option<HudDragState>,
    pub resizing_hud: Option<crate::overlay_ui::HudResize>,
    pub color_picker: Option<crate::overlay_ui::ColorPicker>,
    pub dragging_slider: Option<(ModId, SliderTarget)>,
    pub capturing_keybind: Option<KeybindSlot>,
    pub show_unbound_mods: bool,
    pub active_guides: Vec<SnapGuide>,
    pub toast: Option<(String, f64)>,
    pub lmb_clicks: VecDeque<f64>,
    pub rmb_clicks: VecDeque<f64>,
    pub sprint_toggled: bool,
    pub zoom_current: f32,
    pub freelook_active: bool,
    pub freelook_yaw_deg: f32,
    pub freelook_pitch_deg: f32,
    pub dirty_save: bool,
    storage_blocked: bool,
    storage_notice: Option<&'static str>,
    last_save_error: Option<f64>,
    pub last_change_secs: f64,
    pub opened_at: Option<f64>,
    pub key_motion: [f32; 13],
    last_key_update: f64,
    pub has_opened_once: bool,
    pub state_version: u64,
    /// Last rendered HUD bounding rectangles `(id, x, y, w, h)` in screen pixels for hit-testing & snapping.
    pub hud_rects: Vec<(ModId, f32, f32, f32, f32)>,
}

impl Default for OverlayRuntime {
    fn default() -> Self {
        Self::new(OverlayStore::default())
    }
}

impl OverlayRuntime {
    /// Loading failures keep the overlay usable without saving defaults over user data.
    pub fn load(path: &Path) -> Self {
        let mut loaded=match OverlayStore::load_checked(path) {
            Ok((store, recovered)) => {
                let mut runtime = Self::new(store);
                if !recovered && !path.exists() {
                    // Seed only new installations. Existing and recovered profiles
                    // retain their preferences, including the shortcut hint.
                    let prefs = &mut runtime.store.prefs;
                    prefs.interface_scale = 85;
                    prefs.glass_opacity = 66;
                    prefs.native_pin = false;
                    prefs.snapping = false;
                    prefs.show_hint_pill = false;
                    prefs.native_preview = false;
                    prefs.native_scene = 3;
                    runtime.inherit_menu_colors();
                }
                if recovered {
                    runtime.storage_notice = Some("Profiles recovered from backup");
                }
                runtime
            }
            Err(error) => {
                eprintln!("Profiles are read-only ({}): {error}", path.display());
                let mut runtime = Self::default();
                runtime.storage_blocked = true;
                runtime.storage_notice = Some("Could not load profiles. Changes won't be saved.");
                runtime
            }
        };
        if let Some(dir)=path.parent() {
            match super::ModLibrary::load(dir) {
                Ok(library)=>for profile in loaded.store.profiles.values_mut() {
                    profile.library=library.clone();
                },
                Err(error)=> {
                    eprintln!("{error}");
                    loaded.storage_notice=Some("Could not read the mod library");
                }
            }
        }
        loaded
    }

    pub fn library(&self)->&super::ModLibrary { &self.store.profile().library }

    pub fn available_binding(&self,slot:KeybindSlot)->bool {
        self.library().includes(match slot {
            KeybindSlot::OpenMenu=>return true,
            KeybindSlot::ToggleSprint=>ModId::ToggleSprint,
            KeybindSlot::Zoom=>ModId::Zoom,
            KeybindSlot::Freelook=>ModId::Freelook,
            KeybindSlot::ModToggle(id)=>id,
        })
    }

    pub fn new(mut store: OverlayStore) -> Self {
        store.sanitize();
        let launcher_theme=crate::menus::TitleTheme::from_launcher(&std::env::var("VALK_MENU_THEME").unwrap_or_default());
        store.prefs.sync_launcher_colors(launcher_theme);
        Self {
            store,
            ram: None,
            launcher_theme,
            mode: OverlayMode::Closed,
            page: OverlayPage::Mods,
            category: ModCategory::All,
            active_mod_settings: None,
            studio: Default::default(),
            counter_query: String::new(),
            counter_page: 0,
            search_query: String::new(),
            search_focused: false,
            scroll_y: 0.0,
            grid_return_y: 0.0,
            native_selected: ModId::Keystrokes,
            dragging_glass: false,
            keyboard_mod: None,
            sky_action: None,
            sky_status: String::new(),
            sky_preview: None,
            hud_library: None,
            editor_settings: false,
            editing_selected: None,
            dragging_hud: None,
            resizing_hud: None,
            color_picker: None,
            dragging_slider: None,
            capturing_keybind: None,
            show_unbound_mods: false,
            active_guides: Vec::new(),
            toast: None,
            lmb_clicks: VecDeque::with_capacity(32),
            rmb_clicks: VecDeque::with_capacity(32),
            sprint_toggled: false,
            zoom_current: 1.0,
            freelook_active: false,
            freelook_yaw_deg: 0.0,
            freelook_pitch_deg: 0.0,
            dirty_save: false,
            storage_blocked: false,
            storage_notice: None,
            last_save_error: None,
            last_change_secs: 0.0,
            opened_at: None,
            key_motion: [0.0; 13],
            last_key_update: 0.0,
            has_opened_once: false,
            state_version: 1,
            hud_rects: Vec::with_capacity(16),
        }
    }

    #[inline]
    pub fn is_open(&self) -> bool {
        self.mode != OverlayMode::Closed
    }

    /// Request a redraw for transient changes without scheduling a profile write.
    #[inline]
    pub(crate) fn invalidate(&mut self) {
        self.state_version = self.state_version.wrapping_add(1).max(1);
    }
    #[inline]
    pub fn mark_changed(&mut self, now_secs: f64) {
        self.dirty_save = true;
        self.last_change_secs = now_secs;
        self.invalidate();
    }

    pub fn push_toast(&mut self, msg: impl Into<String>, now_secs: f64) {
        self.toast = Some((msg.into(), now_secs + 1.8));
        self.invalidate();
    }

    /// All transitions release pointer state. Menu navigation preserves the active page and focus.
    fn transition(&mut self, mode: OverlayMode) {
        self.mode = mode;
        if let Some(editor) = &mut self.ram { editor.cancel(); }
        self.studio.clear_controls();
        self.dragging_glass = false;
        self.keyboard_mod = None;
        self.hud_library = None;
        self.editor_settings = false;
        self.dragging_hud = None;
        self.dragging_slider = None;
        self.resizing_hud = None;
        self.color_picker = None;
        self.active_guides.clear();
        if mode != OverlayMode::Closed {
            self.has_opened_once = true;
        }
        if mode != OverlayMode::Menu {
            self.search_focused = false;
            self.capturing_keybind = None;
        }
        self.invalidate();
    }

    pub fn open_menu(&mut self) {
        self.transition(OverlayMode::Menu);
    }

    pub fn enter_editor(&mut self) {
        self.active_mod_settings = None;
        self.transition(OverlayMode::HudEditor);
    }

    pub fn close(&mut self) {
        self.transition(OverlayMode::Closed);
    }

    /// Checks whether `id` is blocked by server rules on `server_host` (e.g. `Freelook` on `*.hypixel.net`).
    pub fn blocked_reason(&self, id: ModId, server_host: &str) -> Option<&'static str> {
        let suffix = id.meta().blocked_suffix?;
        let host = server_host.trim().split(':').next().unwrap_or("");
        let start = host.len().checked_sub(suffix.len())?;
        let boundary = start == 0 || host.as_bytes()[start - 1] == b'.';
        (boundary && host.as_bytes()[start..].eq_ignore_ascii_case(suffix.as_bytes())).then_some(suffix)
    }

    /// Returns true if `id` is both enabled in the active profile AND allowed on `server_host`.
    #[inline]
    pub fn is_mod_active(&self, id: ModId, server_host: &str) -> bool {
        self.store.profile().get(id).enabled && self.blocked_reason(id, server_host).is_none()
    }

    /// Quantize only active press/release transitions so idle HUDs still hit the batch cache.
    pub fn update_key_motion(&mut self, tel: &OverlayTelemetry) -> u64 {
        let dt = (tel.elapsed_secs - self.last_key_update).clamp(0.0, 0.1) as f32;
        self.last_key_update = tel.elapsed_secs;
        let speed = self.store.profile().get(ModId::Keystrokes).val(crate::details::Field::KeySpeed) as f32 * 0.01;
        let dt = if speed == 0. { 1. } else { dt * speed };
        let mut signature = 0;
        for (i, down) in [tel.key_w, tel.key_a, tel.key_s, tel.key_d, tel.key_lmb, tel.key_rmb, tel.key_space]
            .into_iter()
            .chain(tel.extra_keys)
            .enumerate()
        {
            let v = &mut self.key_motion[i];
            *v = if down { (*v + dt * 18.0).min(1.0) } else { (*v - dt * 10.0).max(0.0) };
            signature |= ((*v * 8.0).round() as u64) << (4 * i);
        }
        signature
    }

    /// Records a mouse click timestamp for the rolling 1.0-second CPS counter.
    pub fn record_click(&mut self, right_button: bool, now_secs: f64) {
        let q = if right_button { &mut self.rmb_clicks } else { &mut self.lmb_clicks };
        q.push_back(now_secs);
        self.prune_clicks(now_secs);
    }

    /// Prunes click timestamps older than 1.0 second and returns `(left_cps, right_cps)`.
    pub fn prune_clicks(&mut self, now_secs: f64) -> (usize, usize) {
        while let Some(&front) = self.lmb_clicks.front() {
            if now_secs - front > 1.0 {
                self.lmb_clicks.pop_front();
            } else {
                break;
            }
        }
        while let Some(&front) = self.rmb_clicks.front() {
            if now_secs - front > 1.0 {
                self.rmb_clicks.pop_front();
            } else {
                break;
            }
        }
        (self.lmb_clicks.len(), self.rmb_clicks.len())
    }

    /// Updates smooth zoom factor every frame (`1.0` when not zooming, up to `zoom_factor` when held).
    pub fn update_zoom(&mut self, zoom_held: bool, dt: f32) -> f32 {
        let cfg = self.store.profile().get(ModId::Zoom);
        if !zoom_held || !cfg.enabled || self.is_open() {
            self.studio.zoom_delta = 0.;
        }
        let target = if cfg.enabled && zoom_held && !self.is_open() {
            (cfg.zoom.factor + self.studio.zoom_delta).clamp(2.0, 8.0)
        } else {
            1.0
        };
        if cfg.zoom.smooth {
            let alpha = (dt * cfg.val(crate::details::Field::ZoomSpeed) as f32).clamp(0.0, 1.0);
            self.zoom_current += (target - self.zoom_current) * alpha;
            if (self.zoom_current - target).abs() < 0.005 {
                self.zoom_current = target;
            }
        } else {
            self.zoom_current = target;
        }
        self.zoom_current
    }

    pub fn keybind_value(&self, slot: KeybindSlot) -> &str {
        match slot {
            KeybindSlot::OpenMenu => &self.store.keybinds.open_menu,
            KeybindSlot::ToggleSprint => &self.store.keybinds.toggle_sprint,
            KeybindSlot::Zoom => &self.store.keybinds.zoom,
            KeybindSlot::Freelook => &self.store.keybinds.freelook,
            KeybindSlot::ModToggle(id) => self.store.keybinds.mod_toggles.get(&id).map_or("", String::as_str),
        }
    }

    fn toggle_for_key(&self, key: &str) -> Option<ModId> {
        self.store.keybinds.mod_toggles.iter()
            .find_map(|(&id, bound)| (self.library().includes(id) && !key.is_empty() && key.eq_ignore_ascii_case(bound)).then_some(id))
    }

    pub fn set_keybind_value(&mut self, slot: KeybindSlot, key: String, now_secs: f64) -> bool {
        // A toggle must never steal a held action, the menu key or another mod's shortcut.
        if !key.is_empty() {
            let conflict = self.toggle_for_key(&key).map(KeybindSlot::ModToggle)
                .filter(|&other| other != slot)
                .or_else(|| {
                    if !matches!(slot, KeybindSlot::ModToggle(_)) {
                        return None;
                    }
                    KeybindSlot::ALL.into_iter().find(|&action| self.available_binding(action) && self.keybind_value(action).eq_ignore_ascii_case(&key))
                });
            if let Some(other) = conflict {
                self.push_toast(format!("{} is bound to {}", super::pretty_key_name(&key), other.label()), now_secs);
                return false;
            }
        }
        match slot {
            KeybindSlot::OpenMenu => self.store.keybinds.open_menu = key,
            KeybindSlot::ToggleSprint => self.store.keybinds.toggle_sprint = key,
            KeybindSlot::Zoom => self.store.keybinds.zoom = key,
            KeybindSlot::Freelook => self.store.keybinds.freelook = key,
            KeybindSlot::ModToggle(id) => {
                if key.is_empty() {
                    self.store.keybinds.mod_toggles.remove(&id);
                } else {
                    self.store.keybinds.mod_toggles.insert(id, key);
                }
            }
        }
        self.mark_changed(now_secs);
        true
    }

    pub(crate) fn toggle_mod(&mut self, id: ModId, host: &str, now_secs: f64) {
        if !self.library().includes(id) { return; }
        if let Some(server) = self.blocked_reason(id, host) {
            self.push_toast(format!("{} is blocked on {server}", id.meta().name), now_secs);
            return;
        }
        let config = self.store.profile_mut().get_mut(id);
        config.enabled = !config.enabled;
        self.mark_changed(now_secs);
    }

    /// The client supplies a non-repeating physical press only during gameplay.
    pub fn handle_mod_shortcut(&mut self, key: &str, host: &str, now_secs: f64) {
        if !self.is_open() && self.capturing_keybind.is_none() && let Some(id) = self.toggle_for_key(key) {
            self.toggle_mod(id, host, now_secs);
        }
    }

    /// Flushes debounced config changes to disk (`>= 0.25s` since last change, or immediate if `force`).
    pub fn maybe_flush_save(&mut self, path: &Path, now_secs: f64, force: bool) {
        if self.is_open() && let Some(message) = self.storage_notice.take() {
            self.push_toast(message, now_secs);
        }
        if self.storage_blocked || !self.dirty_save || path.as_os_str().is_empty() {
            return;
        }
        if !force && (now_secs - self.last_change_secs < 0.25
            || self.last_save_error.is_some_and(|last| (0.0..5.0).contains(&(now_secs - last)))) {
            return;
        }
        match self.store.save_atomic(path) {
            Ok(()) => {
                self.dirty_save = false;
                self.last_save_error = None;
            }
            Err(error) => {
                if self.last_save_error.is_none() {
                    eprintln!("Could not save profiles ({}): {error}", path.display());
                    self.push_toast("Could not save profiles. Retrying shortly.", now_secs);
                }
                self.last_save_error = Some(now_secs);
            }
        }
    }
}
