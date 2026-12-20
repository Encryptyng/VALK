//! Profile migration, persisted preferences, keybinds and atomic store updates.
use super::{ACCENT_THEMES, BEDWARS_ITEMS, COUNTER_LIMIT, ModConfig, ModId, counter_catalog, rgb_u8};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
mod storage;

/// ModId is dense and stable within this binary. Only named keys cross the
/// serialization boundary, so older profiles and shared layouts keep working.
#[derive(Clone, Debug, PartialEq)]
pub struct ModSettings(Box<[Option<ModConfig>]>);

impl ModSettings {
    #[inline]
    pub fn get(&self, id: &ModId) -> Option<&ModConfig> {
        self.0[*id as usize].as_ref()
    }

    #[inline]
    pub fn get_mut(&mut self, id: &ModId) -> Option<&mut ModConfig> {
        self.0[*id as usize].as_mut()
    }

    pub fn remove(&mut self, id: &ModId) -> Option<ModConfig> {
        self.0[*id as usize].take()
    }

    pub fn len(&self) -> usize {
        self.0.iter().flatten().count()
    }

    pub fn is_empty(&self) -> bool {
        self.0.iter().all(Option::is_none)
    }
}

impl Serialize for ModSettings {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_map(ModId::ALL.into_iter().filter_map(|id| {
            self.get(&id).map(|config| (id, config))
        }))
    }
}

impl<'de> Deserialize<'de> for ModSettings {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let mut map = super::registry::read_mod_map(deserializer)?;
        Ok(Self(ModId::ALL.into_iter().map(|id| map.remove(&id)).collect()))
    }
}

/// A named profile containing full settings and HUD layout for every mod.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OverlayProfile {
    pub mods: ModSettings,
    // Never persist the effective values over the user's enabled flags or layout.
    #[serde(skip)]
    pub(crate) library: super::ModLibrary,
}

impl OverlayProfile {
    pub fn default_profile() -> Self {
        let mods = ModSettings(ModId::ALL.into_iter().map(|id| Some(ModConfig::default_for(id))).collect());
        Self { mods, library:Default::default() }
    }

    fn wars_preset() -> Self {
        let mut p = Self::default_profile();
        for id in [ModId::Ping, ModId::ArmorStatus, ModId::PotionEffects, ModId::ReachCombo] {
            p.get_mut(id).enabled = true;
        }
        p
    }

    pub fn bedwars_preset() -> Self {
        let mut p = Self::wars_preset();
        p.get_mut(ModId::ScoreboardTweaks).scoreboard.hide_numbers = true;
        p
    }

    pub fn skywars_preset() -> Self {
        let mut p = Self::wars_preset();
        p.get_mut(ModId::Coordinates).enabled = false;
        p
    }

    pub fn ensure_all_mods(&mut self) {
        // Older profiles stored the fixed Bed Wars strip as Inventory HUD mode 1.
        if self.mods.get(&ModId::ItemCounter).is_none()
            && let Some(inv) = self.mods.get_mut(&ModId::InventoryHud)
            && inv.mode == 1
        {
            inv.mode = 0;
            let mut counter = inv.clone();
            counter.hud.counter_items = BEDWARS_ITEMS.to_vec();
            inv.enabled = false;
            self.mods.0[ModId::ItemCounter as usize] = Some(counter);
        }
        let ch = self.get_mut(ModId::Crosshair);
        ch.sanitize_reticle();
        self.get_mut(ModId::Keystrokes).keystrokes.keys.truncate(6);
        let cps = self.get_mut(ModId::Cps);
        cps.hud.caption = cps.hud.caption.chars().take(16).collect();
        let counter = self.get_mut(ModId::ItemCounter);
        let mut seen = BTreeSet::new();
        counter.hud.counter_items.truncate(COUNTER_LIMIT);
        counter.hud.counter_items.retain(|id| seen.insert(*id) && counter_catalog().iter().any(|e| e.0 == *id));
        if counter.hud.counter_items.is_empty() {
            counter.hud.counter_items = BEDWARS_ITEMS.to_vec();
        }
        counter.mode = counter.mode.min(1);
        for id in ModId::ALL {
            self.get_mut(id);
        }
    }

    #[inline]
    pub fn get(&self, id: ModId) -> &ModConfig {
        if !self.library.includes(id) {
            static UNAVAILABLE: std::sync::LazyLock<Vec<ModConfig>> = std::sync::LazyLock::new(|| {
                ModId::ALL.into_iter().map(|id| {
                    let mut cfg=ModConfig::default_for(id);
                    cfg.enabled=false;
                    cfg
                }).collect()
            });
            return &UNAVAILABLE[id as usize];
        }
        self.mods.get(&id).expect("ensure_all_mods guarantees every ModId exists")
    }

    #[inline]
    pub fn get_mut(&mut self, id: ModId) -> &mut ModConfig {
        self.mods.0[id as usize].get_or_insert_with(|| ModConfig::default_for(id))
    }

    pub fn enabled_count(&self) -> usize {
        ModId::ALL.iter().filter(|&&id| self.library.includes(id) && self.mods.get(&id).is_some_and(|c| c.enabled)).count()
    }
}

/// Overlay-specific rebindable keybinds (winit physical key debug names, e.g. `"ShiftRight"`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OverlayKeybinds {
    pub open_menu: String,
    pub toggle_sprint: String,
    pub zoom: String,
    pub freelook: String,
    /// Optional enable/disable shortcuts, separate from the held action keys.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    #[serde(deserialize_with = "super::registry::read_mod_map")]
    pub mod_toggles: BTreeMap<ModId, String>,
}

impl Default for OverlayKeybinds {
    fn default() -> Self {
        Self {
            open_menu: KeybindSlot::OpenMenu.default_key().to_owned(),
            toggle_sprint: KeybindSlot::ToggleSprint.default_key().to_owned(),
            zoom: KeybindSlot::Zoom.default_key().to_owned(),
            freelook: KeybindSlot::Freelook.default_key().to_owned(),
            mod_toggles: BTreeMap::new(),
        }
    }
}

/// Selectable keybind slots on the Keybinds screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeybindSlot {
    OpenMenu,
    ToggleSprint,
    Zoom,
    Freelook,
    ModToggle(ModId),
}

impl KeybindSlot {
    pub const ALL: [KeybindSlot; 4] =
        [KeybindSlot::OpenMenu, KeybindSlot::ToggleSprint, KeybindSlot::Zoom, KeybindSlot::Freelook];

    pub const fn label(self) -> &'static str {
        match self {
            KeybindSlot::OpenMenu => "Open mods menu",
            KeybindSlot::ToggleSprint => "Toggle sprint",
            KeybindSlot::Zoom => "Zoom (hold)",
            KeybindSlot::Freelook => "Freelook (hold)",
            KeybindSlot::ModToggle(id) => id.meta().name,
        }
    }

    pub const fn default_key(self) -> &'static str {
        match self {
            KeybindSlot::OpenMenu => "ShiftRight",
            KeybindSlot::ToggleSprint => "ControlLeft",
            KeybindSlot::Zoom => "KeyC",
            KeybindSlot::Freelook => "AltLeft",
            KeybindSlot::ModToggle(_) => "",
        }
    }
}

/// Percentages of the display-dependent menu size. 100 is Auto.
pub const INTERFACE_SCALES: [u16; 6] = [70, 85, 100, 115, 130, 150];

pub const DEFAULT_MENU_BG: [u8; 3] = [13, 17, 21];
pub const DEFAULT_SIDEBAR_BG: [u8; 3] = [15, 17, 21];

#[derive(Clone,Copy,Debug,Default,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="snake_case")]
pub enum SidebarLayout {
    #[default]
    Auto,
    Wide,
    Compact,
    Icons,
}

pub const DEFAULT_CARD_BG: [u8; 3] = [27, 33, 40];

/// Only affects the overlay controls. HUD widgets keep their individual font and shape.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MenuStyle {
    #[default]
    Modern,
    Minecraft,
}

impl MenuStyle {
    /// Used when the menu dimmer is active and the player has not selected a GUI Blur strength.
    pub fn backdrop_radius(self, height: u32) -> u32 {
        match self {
            Self::Modern => (height / 114).clamp(3, 14),
            Self::Minecraft => (height / 180).clamp(2, 9),
        }
    }
}

/// Global theme & behavior preferences persisted alongside profiles.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OverlayPrefs {
    /// Personal shortcuts stay local when sharing or switching HUD profiles.
    #[serde(deserialize_with = "super::registry::read_mod_set")]
    pub favorites: BTreeSet<ModId>,
    /// Relative to the automatic window scale. Old profiles inherit the automatic size.
    pub interface_scale: u16,
    pub menu_style: MenuStyle,
    /// Keep rounded controls with bitmap labels. HUD font choices stay independent.
    pub minecraft_text: bool,
    /// Overlay labels are independent of title-screen and individual HUD fonts.
    pub overlay_pixel_text: bool,
    pub reduce_motion: bool,
    pub accent_idx: usize,
    pub custom_accent: Option<[u8; 3]>,
    /// Accent, background, card and sidebar independently inherit after a reset.
    /// Old profiles without this field retain their explicit selections.
    pub(crate) launcher_colors: u8,
    /// None follows the launcher. Individual overrides remain independent of the base palette.
    pub(crate) menu_palette: Option<crate::menus::TitleTheme>,
    pub menu_background: [u8; 3],
    pub card_background: [u8; 3],
    pub dim_backdrop: bool,
    pub glass_menu: bool,
    pub tabbed_menu: bool,
    pub native_menu: bool,
    pub sidebar_layout: SidebarLayout,
    pub sidebar_background: [u8;3],
    pub native_preview: bool,
    pub native_scene: u8,
    #[serde(default, rename="native_accent", skip_serializing)]
    legacy_accent: u8,
    pub native_pin: bool,
    pub glass_opacity: u8,
    pub catalog_list: bool,
    pub start_in_editor: bool,
    pub snapping: bool,
    pub show_hint_pill: bool,
}

impl OverlayPrefs {
    pub fn wide_sidebar(&self)->bool {
        self.sidebar_layout==SidebarLayout::Wide ||
            (self.sidebar_layout==SidebarLayout::Auto && self.glass_menu && !self.native_menu)
    }

    pub fn catalog_layout(&self) -> bool {
        !self.native_menu && self.menu_style == MenuStyle::Modern && !self.tabbed_menu
    }

    pub fn blur_menu_backdrop(&self) -> bool {
        self.dim_backdrop && !self.native_menu && (!self.catalog_layout() || self.glass_menu)
    }
}

impl Default for OverlayPrefs {
    fn default() -> Self {
        Self {
            favorites: BTreeSet::new(),
            interface_scale: 100,
            menu_style: MenuStyle::default(),
            minecraft_text: false,
            overlay_pixel_text: false,
            reduce_motion: false,
            accent_idx: 0,
            custom_accent: None,
            launcher_colors: 0,
            menu_palette: None,
            menu_background: DEFAULT_MENU_BG,
            card_background: DEFAULT_CARD_BG,
            dim_backdrop: true,
            glass_menu: true,
            tabbed_menu: false,
            native_menu: false,
            sidebar_layout: SidebarLayout::Auto,
            sidebar_background: DEFAULT_SIDEBAR_BG,
            native_preview: true,
            native_scene: 0,
            legacy_accent: 0,
            native_pin: true,
            glass_opacity: 52,
            catalog_list: false,
            start_in_editor: false,
            snapping: true,
            show_hint_pill: true,
        }
    }
}

/// Top-level JSON-persisted store saved to `.local/overlay_profiles.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OverlayStore {
    pub saved_reticles: Vec<ModConfig>,
    pub active_profile: String,
    pub profiles: BTreeMap<String, OverlayProfile>,
    pub prefs: OverlayPrefs,
    pub keybinds: OverlayKeybinds,
}

impl Default for OverlayStore {
    fn default() -> Self {
        let mut profiles = BTreeMap::new();
        profiles.insert("Default".to_owned(), OverlayProfile::default_profile());
        profiles.insert("Bedwars".to_owned(), OverlayProfile::bedwars_preset());
        profiles.insert("Skywars".to_owned(), OverlayProfile::skywars_preset());
        Self {
            saved_reticles: Vec::new(),
            active_profile: "Default".to_owned(),
            profiles,
            prefs: OverlayPrefs::default(),
            keybinds: OverlayKeybinds::default(),
        }
    }
}

impl OverlayStore {
    pub fn sanitize(&mut self) {
        if self.profiles.is_empty() {
            *self = Self::default();
            return;
        }
        self.saved_reticles.truncate(3);
        for cfg in &mut self.saved_reticles {
            cfg.sanitize_reticle();
        }
        for profile in self.profiles.values_mut() {
            profile.ensure_all_mods();
        }
        if !self.profiles.contains_key(&self.active_profile) {
            self.active_profile = self.profiles.keys().next().cloned().unwrap_or_else(|| "Default".to_owned());
        }
        if !INTERFACE_SCALES.contains(&self.prefs.interface_scale) {
            self.prefs.interface_scale = 100;
        }
        // Old Flat profiles already set native_menu. Ignore the retired corner flag.
        self.prefs.menu_style=MenuStyle::Modern;
        self.prefs.tabbed_menu=false;
        let old=std::mem::take(&mut self.prefs.legacy_accent);
        if self.prefs.native_menu && self.prefs.custom_accent.is_none() && self.prefs.accent_idx==0 && old>0 {
            self.prefs.custom_accent=[[155,182,255],[188,159,255],[253,153,181],[255,184,113],[255,255,255]].get(old as usize-1).copied();
        }
        self.prefs.native_scene = self.prefs.native_scene.min(3);
        self.prefs.glass_opacity = self.prefs.glass_opacity.clamp(34, 92);
        if self.prefs.accent_idx >= ACCENT_THEMES.len() {
            self.prefs.accent_idx = 0;
        }
    }

    #[inline]
    pub fn profile(&self) -> &OverlayProfile {
        self.profiles
            .get(&self.active_profile)
            .or_else(|| self.profiles.values().next())
            .expect("sanitize guarantees at least one profile")
    }

    #[inline]
    pub fn profile_mut(&mut self) -> &mut OverlayProfile {
        let key = self.active_profile.clone();
        self.profiles.entry(key).or_insert_with(OverlayProfile::default_profile)
    }

    #[inline]
    pub fn accent_rgb(&self) -> [u8; 3] {
        self.prefs.custom_accent.unwrap_or_else(|| ACCENT_THEMES[self.prefs.accent_idx.min(ACCENT_THEMES.len() - 1)].0)
    }

    pub fn accent_rgba(&self, alpha: f32) -> [f32; 4] {
        rgb_u8(self.accent_rgb(), alpha)
    }
}

#[test]
fn legacy_screenshot_entries_do_not_discard_profiles() {
    let mut json = serde_json::to_value(OverlayStore::default()).unwrap();
    let mods = json["profiles"]["Default"]["mods"].as_object_mut().unwrap();
    let old = mods.remove("skin_layers").unwrap();
    mods.remove("wavy_capes");
    mods.insert("screenshots".into(),old);
    json["prefs"]["favorites"] = serde_json::json!(["screenshots","fps"]);
    json["keybinds"]["mod_toggles"] = serde_json::json!({"screenshots":"KeyT","fps":"KeyF"});
    let mut store: OverlayStore = serde_json::from_value(json).unwrap();
    store.sanitize();
    assert_eq!(store.profile().mods.len(),ModId::ALL.len());
    assert_eq!(store.prefs.favorites,BTreeSet::from([ModId::Fps]));
    assert_eq!(store.keybinds.mod_toggles[&ModId::Fps],"KeyF");
    assert!(!serde_json::to_string(&store).unwrap().contains("screenshots"));
}
