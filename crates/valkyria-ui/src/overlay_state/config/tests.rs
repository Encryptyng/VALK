use super::*;
use serde_json::{Value, json};

#[test]
fn legacy_flat_keys_survive_loading_and_resaving() {
    // Includes non-default fields from each independent group and numeric map keys.
    let old = json!({
        "enabled": true, "locked": true, "x": 0.25, "y": 0.75,
        "bg_color": [1, 2, 3], "chroma": true, "text_shadow": false,
        "keys": ["KeyR", "KeyE"], "press_color": [17, 18, 19], "show_mouse": false,
        "caption": "Combo", "counter_items": [35, 266], "clock_seconds": true,
        "crosshair_style": "pixels", "crosshair_size": 22, "crosshair_gap": 3,
        "crosshair_color": [4, 5, 6], "pixels": [7, 1, 7],
        "zoom_factor": 6.5, "smooth_zoom": false, "item_spin_speed": 80,
        "item_bounce": false, "item_settle": false, "effect_strength": 71, "effect_color": [7, 8, 9],
        "classic_eat": false, "bow_fov": false, "scoreboard_hidden": true,
        "scoreboard_hide_numbers": false, "timestamps": false, "group_repeats": false,
        "hand_presets": {"35": {"scale": -3}}, "details": {"padding": 9}
    });
    let config: ModConfig = serde_json::from_value(old.clone()).unwrap();
    assert_eq!(config.reticle.style, CrosshairStyle::Pixels);
    assert_eq!(config.style.bg_color, [1, 2, 3]);
    assert_eq!(config.effects.color, [7, 8, 9]);
    assert_eq!(config.hand_presets[&35].scale, -3);
    assert_eq!(config.val(Field::Padding), 9);
    let saved = serde_json::to_value(&config).unwrap();
    for (key, value) in old.as_object().unwrap() {
        if key != "hand_presets" {
            assert_eq!(&saved[key], value, "legacy field {key}");
        }
    }
    assert_eq!(saved["hand_presets"]["35"]["scale"], -3);
    for group in [
        "style",
        "hud",
        "keystrokes",
        "reticle",
        "zoom",
        "items",
        "effects",
        "animations",
        "scoreboard",
        "chat",
    ] {
        assert!(saved.get(group).is_none(), "leaked group {group}");
    }
}

#[test]
fn sparse_profiles_default_independently_and_round_trip_all_builtin_mods() {
    let empty: ModConfig = serde_json::from_str("{}").unwrap();
    assert_eq!(empty, ModConfig::default());
    let partial: ModConfig = serde_json::from_str(r#"{"crosshair_size":30,"future_field":true}"#).unwrap();
    let mut expected = empty;
    expected.reticle.size = 30;
    assert_eq!(partial, expected);

    for id in ModId::ALL {
        let config = ModConfig::default_for(id);
        let wire = serde_json::to_vec(&config).unwrap();
        let data: Value = serde_json::from_slice(&wire).unwrap();
        assert_eq!(data.get("counter_items").is_some(), id == ModId::ItemCounter);
        for omitted in ["keys", "caption", "pixels", "png", "hand_presets", "details"] {
            assert!(data.get(omitted).is_none(), "unexpected {omitted} on {id:?}");
        }
        let restored: ModConfig = serde_json::from_slice(&wire).unwrap();
        assert_eq!(restored, config, "{id:?}");
    }
}
