use super::*;
use std::sync::atomic::{AtomicU64, Ordering};
use crate::overlay_state::{ModId, OverlayRuntime};
use serde_json::Value;

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("valk-profiles-{}-{id}", std::process::id()));
        fs::create_dir(&root).unwrap();
        Self(root)
    }

    fn path(&self) -> PathBuf {
        self.0.join("profiles.json")
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn first_run_and_legacy_migration_do_not_write_during_loading() {
    let dir = Fixture::new();
    let path = dir.path();
    assert_eq!(OverlayStore::load_checked(&path).unwrap().0, OverlayStore::default());
    assert!(!path.exists());
    let legacy = br#"{
        "active_profile":"Home", "profiles":{"Home":{"mods":{
            "inventory_hud":{"mode":1,"enabled":true,"x":0.23,"y":0.45}
        }}}, "prefs":{"snapping":false}
    }"#;
    fs::write(&path, legacy).unwrap();
    let (store, recovered) = OverlayStore::load_checked(&path).unwrap();
    assert!(!recovered);
    assert!(!store.prefs.snapping);
    assert_eq!(store.active_profile, "Home");
    assert_eq!(store.profile().mods.len(), ModId::ALL.len());
    let counter = store.profile().get(ModId::ItemCounter);
    assert!(counter.enabled);
    assert_eq!(counter.x, 0.23);
    assert!(!store.profile().get(ModId::InventoryHud).enabled);
    assert_eq!(fs::read(&path).unwrap(), legacy);
    store.save_atomic(&path).unwrap();
    assert_eq!(fs::read(sibling(&path, ".bak")).unwrap(), legacy);
    let json: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(json["schema_version"], SCHEMA_VERSION);
    assert_eq!(store, OverlayStore::load_checked(&path).unwrap().0);
}

#[test]
fn invalid_or_future_file_survives_edits_and_forced_flush() {
    let dir = Fixture::new();
    let path = dir.path();
    for invalid in [
        b"broken".as_slice(),
        br#"{}"#,
        br#"{"profiles":{}}"#,
        br#"{"schema_version":99}"#,
    ] {
        fs::write(&path, invalid).unwrap();
        let mut runtime = OverlayRuntime::load(&path);
        runtime.store.prefs.snapping = false;
        runtime.mark_changed(1.);
        runtime.open_menu();
        runtime.maybe_flush_save(&path, 2., true);
        assert!(runtime.toast.is_some());
        assert_eq!(fs::read(&path).unwrap(), invalid);
        assert!(runtime.store.save_atomic(&path).is_err());
    }
}

#[test]
fn recovered_store_keeps_the_good_backup_and_archives_the_damaged_bytes() {
    let dir = Fixture::new();
    let path = dir.path();
    let mut store = OverlayStore::default();
    store.active_profile = "Bedwars".into();
    store.save_atomic(&path).unwrap();
    let good = fs::read(&path).unwrap();
    store.active_profile = "Skywars".into();
    store.save_atomic(&path).unwrap();
    fs::write(&path, b"incomplete").unwrap();

    let mut runtime = OverlayRuntime::load(&path);
    assert_eq!(runtime.store.active_profile, "Bedwars");
    assert_eq!(fs::read(&path).unwrap(), b"incomplete");
    runtime.store.prefs.snapping = false;
    runtime.mark_changed(1.);
    runtime.maybe_flush_save(&path, 1.1, false);
    assert_eq!(fs::read(&path).unwrap(), b"incomplete");
    runtime.maybe_flush_save(&path, 1.3, false);
    assert!(!runtime.dirty_save);
    assert_eq!(OverlayStore::load_checked(&path).unwrap().0, runtime.store);
    assert_eq!(fs::read(sibling(&path, ".bak")).unwrap(), good);
    assert!(fs::read_dir(&dir.0).unwrap().flatten().any(|e| {
        e.file_name().to_string_lossy().contains(".damaged-") && fs::read(e.path()).unwrap() == b"incomplete"
    }));
}

#[test]
fn unsupported_schema_cannot_be_downgraded_even_with_a_valid_backup() {
    let dir = Fixture::new();
    let path = dir.path();
    let store = OverlayStore::default();
    store.save_atomic(&sibling(&path, ".bak")).unwrap();
    fs::write(&path, br#"{"schema_version":100}"#).unwrap();
    assert!(OverlayStore::load_checked(&path).is_err());
    assert!(store.save_atomic(&path).is_err());
    assert_eq!(fs::read(&path).unwrap(), br#"{"schema_version":100}"#);
}

#[test]
fn failure_to_update_backup_never_truncates_primary() {
    let dir = Fixture::new();
    let path = dir.path();
    let mut store = OverlayStore::default();
    store.save_atomic(&path).unwrap();
    let before = fs::read(&path).unwrap();
    fs::create_dir(sibling(&path, ".bak")).unwrap();
    store.prefs.snapping = false;
    assert!(store.save_atomic(&path).is_err());
    assert_eq!(fs::read(&path).unwrap(), before);
}

#[test]
#[ignore = "set VALK_PROFILE_FIXTURE to a local profile file for a read-only compatibility check"]
fn existing_profile_round_trip() {
    let input = PathBuf::from(std::env::var_os("VALK_PROFILE_FIXTURE").unwrap());
    let original = fs::read(input).unwrap();
    let dir = Fixture::new();
    let path = dir.path();
    fs::write(&path, &original).unwrap();
    let (store, recovered) = OverlayStore::load_checked(&path).unwrap();
    assert!(!recovered);
    store.save_atomic(&path).unwrap();
    assert_eq!(store, OverlayStore::load_checked(&path).unwrap().0);
    let old: Value = serde_json::from_slice(&original).unwrap();
    let new: Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
    for (name, profile) in old["profiles"].as_object().unwrap() {
        for (id, fields) in profile["mods"].as_object().unwrap() {
            for (key, value) in fields.as_object().unwrap() {
                assert_eq!(value, &new["profiles"][name]["mods"][id][key], "{id}.{key}");
            }
        }
    }
}

#[test]
fn new_menu_uses_the_starter_appearance_only_once() {
    let dir = Fixture::new();
    let path = dir.path();
    let mut rt = OverlayRuntime::load(&path);
    let stock = OverlayStore::default();
    let prefs = &rt.store.prefs;
    assert_eq!(prefs.interface_scale, 85);
    assert_eq!(prefs.sidebar_layout, crate::overlay_state::SidebarLayout::Auto);
    assert!(prefs.catalog_layout() && prefs.glass_menu && prefs.blur_menu_backdrop());
    assert!(!prefs.native_pin && !prefs.snapping && !prefs.show_hint_pill);
    assert!(!prefs.start_in_editor && !prefs.overlay_pixel_text && !prefs.reduce_motion);
    assert!(!prefs.native_menu && !prefs.catalog_list && !prefs.native_preview);
    assert_eq!((prefs.glass_opacity, prefs.native_scene), (66, 3));
    assert!(!prefs.minecraft_text && prefs.menu_palette.is_none());
    assert_eq!(prefs.menu_background, rt.launcher_theme.launcher_colors().background);
    assert_eq!(rt.store.profiles, stock.profiles);
    assert_eq!(rt.store.keybinds, stock.keybinds);
    assert_eq!(rt.store.active_profile, stock.active_profile);
    assert!(prefs.favorites.is_empty() && rt.store.saved_reticles.is_empty());
    assert!(!path.exists());

    rt.store.prefs.interface_scale = 115;
    rt.store.prefs.sidebar_layout = crate::overlay_state::SidebarLayout::Icons;
    rt.store.prefs.glass_menu = false;
    rt.store.prefs.native_pin = true;
    rt.store.prefs.snapping = true;
    rt.store.prefs.show_hint_pill = true;
    rt.store.prefs.native_preview = true;
    rt.store.prefs.glass_opacity = 38;
    rt.store.save_atomic(&path).unwrap();
    assert_eq!(OverlayRuntime::load(&path).store, rt.store);
    fs::rename(&path, sibling(&path, ".bak")).unwrap();
    assert_eq!(OverlayRuntime::load(&path).store, rt.store);
}
