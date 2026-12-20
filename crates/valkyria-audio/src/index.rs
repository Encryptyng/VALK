//! Minecraft 1.8.9 launcher asset index (`assets/indexes/1.8.json`) and `sounds.json` registry.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::spatial::SoundCategory;

/// Maximum recursion depth when resolving nested `"type": "event"` sound entries.
const MAX_EVENT_RECURSION_DEPTH: usize = 16;

/// Errors returned while parsing asset indices, `sounds.json`, decoding audio, or managing playback.
#[derive(Debug, Error)]
pub enum AudioError {
    #[error("failed to parse JSON: {0}")]
    Json(#[from] serde_json::Error),

    #[error("invalid asset hash '{hash}' for object '{key}'")]
    InvalidAssetHash { key: String, hash: String },

    #[error("invalid sound entry '{name}' in event '{event}': {reason}")]
    InvalidSoundEntry {
        event: String,
        name: String,
        reason: &'static str,
    },

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("failed to decode OGG Vorbis audio: {0}")]
    Decode(String),

    #[error("unsupported audio channel count: {0}")]
    UnsupportedChannels(usize),

    #[error("audio stream contains no decoded frames")]
    EmptyAudio,

    #[error("asset '{key}' not found in asset index")]
    MissingAsset { key: String },

    #[error("audio output error: {0}")]
    Output(String),
}

/// A single entry in an official Minecraft launcher asset index (`assets/indexes/1.8.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssetObject {
    pub hash: String,
    pub size: u64,
}

impl AssetObject {
    /// Validates that the hash is a non-empty hexadecimal string of at least 2 characters.
    pub fn is_valid_hash(&self) -> bool {
        self.hash.len() >= 2 && self.hash.bytes().all(|b| b.is_ascii_hexdigit())
    }

    /// Returns the relative path `objects/<hash[0..2]>/<hash>` inside the `assets` directory.
    pub fn relative_object_path(&self) -> Option<PathBuf> {
        if !self.is_valid_hash() {
            return None;
        }
        let prefix = &self.hash[..2];
        let mut path = PathBuf::from("objects");
        path.push(prefix);
        path.push(&self.hash);
        Some(path)
    }

    /// Resolves this object to `<assets_dir>/objects/<hash[0..2]>/<hash>`.
    pub fn resolve_path(&self, assets_dir: impl AsRef<Path>) -> Option<PathBuf> {
        let rel = self.relative_object_path()?;
        Some(assets_dir.as_ref().join(rel))
    }
}

/// Parsed Minecraft launcher asset index (`assets/indexes/1.8.json`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssetIndex {
    #[serde(default)]
    pub objects: HashMap<String, AssetObject>,
}

impl AssetIndex {
    /// Parses an official Minecraft asset index JSON string (e.g. `1.8.json`).
    pub fn from_json(json: &str) -> Result<Self, AudioError> {
        let index: Self = serde_json::from_str(json)?;
        for (key, obj) in &index.objects {
            if !obj.is_valid_hash() {
                return Err(AudioError::InvalidAssetHash {
                    key: key.clone(),
                    hash: obj.hash.clone(),
                });
            }
        }
        Ok(index)
    }

    /// Looks up raw metadata for a logical asset path (e.g. `"minecraft/sounds/dig/stone1.ogg"`).
    #[inline]
    pub fn get(&self, logical_path: &str) -> Option<&AssetObject> {
        self.objects.get(logical_path)
    }

    /// Resolves a logical asset path into `<assets_dir>/objects/<hash[0..2]>/<hash>`.
    pub fn resolve_object_path(
        &self,
        assets_dir: impl AsRef<Path>,
        logical_path: &str,
    ) -> Option<PathBuf> {
        self.objects.get(logical_path)?.resolve_path(assets_dir)
    }

    /// Resolves a logical asset path into the relative path `objects/<hash[0..2]>/<hash>`.
    pub fn resolve_relative_path(&self, logical_path: &str) -> Option<PathBuf> {
        self.objects.get(logical_path)?.relative_object_path()
    }

    /// Resolves a `sounds.json` sound name (e.g. `"dig/stone1"` or `"minecraft:dig/stone1"`)
    /// into `<assets_dir>/objects/<hash[0..2]>/<hash>`.
    pub fn resolve_sound_path(
        &self,
        assets_dir: impl AsRef<Path>,
        sound_name: &str,
    ) -> Option<PathBuf> {
        let key = sound_name_to_asset_key("minecraft", sound_name);
        self.resolve_object_path(assets_dir, &key)
    }

    /// Number of indexed asset entries.
    #[inline]
    pub fn len(&self) -> usize {
        self.objects.len()
    }

    /// Returns `true` if the index contains no entries.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.objects.is_empty()
    }
}

/// Converts a `sounds.json` sound entry name into its `1.8.json` logical asset key.
///
/// Matches `SoundHandler.loadSoundResource`:
/// - `"dig/stone1"` with default domain `"minecraft"` -> `"minecraft/sounds/dig/stone1.ogg"`
/// - `"custom:fx/boom"` -> `"custom/sounds/fx/boom.ogg"`
pub fn sound_name_to_asset_key(default_domain: &str, sound_name: &str) -> String {
    let (domain, path) = match sound_name.split_once(':') {
        Some((d, p)) if !d.is_empty() => (d, p),
        Some((_, p)) => (default_domain, p),
        None => (default_domain, sound_name),
    };
    let path = path.strip_suffix(".ogg").unwrap_or(path);
    format!("{domain}/sounds/{path}.ogg")
}

/// Whether a `sounds.json` entry refers to an `.ogg` sound file or another sound event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum SoundEntryType {
    #[default]
    #[serde(rename = "file")]
    File,
    #[serde(rename = "event")]
    Event,
}

/// A single weighted sound variant inside a `sounds.json` event definition.
#[derive(Debug, Clone, PartialEq)]
pub struct SoundEntry {
    pub name: String,
    pub volume: f32,
    pub pitch: f32,
    pub weight: u32,
    pub kind: SoundEntryType,
    pub stream: bool,
}

impl SoundEntry {
    /// Creates a default file entry with volume `1.0`, pitch `1.0`, weight `1`, `stream = false`.
    pub fn file(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            volume: 1.0,
            pitch: 1.0,
            weight: 1,
            kind: SoundEntryType::File,
            stream: false,
        }
    }
}

/// A parsed sound event entry from `sounds.json`.
#[derive(Debug, Clone, PartialEq)]
pub struct SoundEventDef {
    pub category: SoundCategory,
    pub replace: bool,
    pub sounds: Vec<SoundEntry>,
}

/// Concrete sound variant chosen by [`SoundRegistry::select_sound`].
#[derive(Debug, Clone, PartialEq)]
pub struct SelectedSound {
    /// Sound name from `sounds.json` (e.g. `"dig/stone1"`).
    pub name: String,
    /// Logical asset index key (e.g. `"minecraft/sounds/dig/stone1.ogg"`).
    pub asset_key: String,
    /// Combined entry volume multiplier.
    pub volume: f32,
    /// Combined entry pitch multiplier.
    pub pitch: f32,
    /// Whether vanilla marks this sound as streaming (`"stream": true`).
    pub stream: bool,
    /// Sound category of the selected event.
    pub category: SoundCategory,
}

#[derive(Deserialize)]
struct RawSoundEventDef {
    #[serde(default)]
    category: SoundCategory,
    #[serde(default)]
    replace: bool,
    #[serde(default)]
    sounds: Vec<RawSoundEntry>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum RawSoundEntry {
    Name(String),
    Object(RawSoundObject),
}

#[derive(Deserialize)]
struct RawSoundObject {
    name: String,
    #[serde(default = "default_one")]
    volume: f32,
    #[serde(default = "default_one")]
    pitch: f32,
    #[serde(default = "default_weight")]
    weight: u32,
    #[serde(default, rename = "type")]
    kind: SoundEntryType,
    #[serde(default)]
    stream: bool,
}

#[inline]
const fn default_one() -> f32 {
    1.0
}

#[inline]
const fn default_weight() -> u32 {
    1
}

/// Registry of parsed 1.8.9 `sounds.json` sound events with weighted random variant selection.
#[derive(Debug, Clone, Default)]
pub struct SoundRegistry {
    events: HashMap<String, SoundEventDef>,
}

impl SoundRegistry {
    /// Creates an empty sound registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Parses a single `sounds.json` document into a new [`SoundRegistry`].
    pub fn from_json(json: &str) -> Result<Self, AudioError> {
        let mut registry = Self::new();
        registry.load_json(json)?;
        Ok(registry)
    }

    /// Loads and merges a `sounds.json` document following vanilla 1.8.9 `replace` semantics
    /// under the default `"minecraft"` domain.
    ///
    /// If an event already exists and `replace` is `false`, new sound entries are appended to
    /// the existing pool. If `replace` is `true`, the previous definition is replaced.
    pub fn load_json(&mut self, json: &str) -> Result<(), AudioError> {
        self.load_json_for_domain("minecraft", json)
    }

    /// Loads and merges a `sounds.json` document for resource domain `domain` (e.g. `"minecraft"`
    /// or a custom resource pack namespace), matching `SoundHandler.loadSoundResource`
    /// (`SoundHandler.java:68-109`).
    pub fn load_json_for_domain(&mut self, domain: &str, json: &str) -> Result<(), AudioError> {
        let clean = json.strip_prefix('\u{FEFF}').unwrap_or(json);
        let raw_map: HashMap<String, RawSoundEventDef> = serde_json::from_str(clean)?;
        let is_minecraft = domain.is_empty() || domain.eq_ignore_ascii_case("minecraft");
        for (raw_event_name, raw_def) in raw_map {
            let event_name = if is_minecraft || raw_event_name.contains(':') {
                raw_event_name
            } else {
                format!("{domain}:{raw_event_name}")
            };
            let mut entries = Vec::with_capacity(raw_def.sounds.len());
            for raw_entry in raw_def.sounds {
                let mut entry = match raw_entry {
                    RawSoundEntry::Name(name) => SoundEntry::file(name),
                    RawSoundEntry::Object(obj) => {
                        if !obj.volume.is_finite() || obj.volume <= 0.0 {
                            return Err(AudioError::InvalidSoundEntry {
                                event: event_name,
                                name: obj.name,
                                reason: "volume must be finite and > 0.0",
                            });
                        }
                        if !obj.pitch.is_finite() || obj.pitch <= 0.0 {
                            return Err(AudioError::InvalidSoundEntry {
                                event: event_name,
                                name: obj.name,
                                reason: "pitch must be finite and > 0.0",
                            });
                        }
                        if obj.weight == 0 {
                            return Err(AudioError::InvalidSoundEntry {
                                event: event_name,
                                name: obj.name,
                                reason: "weight must be > 0",
                            });
                        }
                        SoundEntry {
                            name: obj.name,
                            volume: obj.volume,
                            pitch: obj.pitch,
                            weight: obj.weight,
                            kind: obj.kind,
                            stream: obj.stream,
                        }
                    }
                };
                if !is_minecraft && !entry.name.contains(':') {
                    entry.name = format!("{domain}:{}", entry.name);
                }
                entries.push(entry);
            }

            if raw_def.replace || !self.events.contains_key(&event_name) {
                self.events.insert(
                    event_name,
                    SoundEventDef {
                        category: raw_def.category,
                        replace: raw_def.replace,
                        sounds: entries,
                    },
                );
            } else if let Some(existing) = self.events.get_mut(&event_name) {
                existing.sounds.extend(entries);
            }
        }
        Ok(())
    }

    /// Prunes unresolvable `SoundEntryType::File` entries when at least one valid sibling exists
    /// in the same event pool (`SoundHandler.java:115-125`).
    ///
    /// Events whose entries ALL fail `asset_exists` are kept intact so headless callers with
    /// precached/fallback clips or explicit `MissingAsset` error checks keep working cleanly.
    /// Returns the total number of pruned entries.
    pub fn prune_missing_entries<F>(&mut self, mut asset_exists: F) -> usize
    where
        F: FnMut(&str) -> bool,
    {
        let mut pruned = 0usize;
        for def in self.events.values_mut() {
            if def.sounds.len() <= 1 {
                continue;
            }
            let mut has_valid_sibling = false;
            let mut keep_flags = Vec::with_capacity(def.sounds.len());
            for entry in &def.sounds {
                let keep = match entry.kind {
                    SoundEntryType::File => {
                        let key = sound_name_to_asset_key("minecraft", &entry.name);
                        asset_exists(&key)
                    }
                    SoundEntryType::Event => true,
                };
                if keep {
                    has_valid_sibling = true;
                }
                keep_flags.push(keep);
            }
            if has_valid_sibling {
                let mut idx = 0usize;
                def.sounds.retain(|_| {
                    let keep = keep_flags[idx];
                    idx += 1;
                    if !keep {
                        pruned += 1;
                    }
                    keep
                });
            }
        }
        pruned
    }

    /// Strict vanilla `SoundHandler.java:115-125` pruning: removes every `SoundEntryType::File`
    /// entry whose `.ogg` asset cannot be resolved via `asset_exists`, even if the event pool
    /// becomes empty. Returns the number of pruned entries.
    pub fn prune_all_missing_entries<F>(&mut self, mut asset_exists: F) -> usize
    where
        F: FnMut(&str) -> bool,
    {
        let mut pruned = 0usize;
        for def in self.events.values_mut() {
            def.sounds.retain(|entry| match entry.kind {
                SoundEntryType::File => {
                    let key = sound_name_to_asset_key("minecraft", &entry.name);
                    if asset_exists(&key) {
                        true
                    } else {
                        pruned += 1;
                        false
                    }
                }
                SoundEntryType::Event => true,
            });
        }
        pruned
    }

    /// Looks up a sound event definition by name (also accepting an optional `"minecraft:"` prefix).
    pub fn get(&self, event_name: &str) -> Option<&SoundEventDef> {
        self.events.get(event_name).or_else(|| {
            event_name
                .strip_prefix("minecraft:")
                .and_then(|stripped| self.events.get(stripped))
        })
    }

    /// Number of registered sound events.
    #[inline]
    pub fn len(&self) -> usize {
        self.events.len()
    }

    /// Returns `true` if the registry has no sound events.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.events.is_empty()
    }

    /// Computes total selection weight for an event, resolving nested `event` entries like vanilla.
    pub fn total_weight(&self, event_name: &str) -> u64 {
        self.event_weight_recursive(event_name, 0)
    }

    fn event_weight_recursive(&self, event_name: &str, depth: usize) -> u64 {
        if depth >= MAX_EVENT_RECURSION_DEPTH {
            return 0;
        }
        let Some(def) = self.get(event_name) else {
            return 0;
        };
        let mut total = 0u64;
        for entry in &def.sounds {
            total = total.saturating_add(self.entry_weight(entry, depth + 1));
        }
        total
    }

    fn entry_weight(&self, entry: &SoundEntry, depth: usize) -> u64 {
        match entry.kind {
            SoundEntryType::File => u64::from(entry.weight),
            SoundEntryType::Event => self.event_weight_recursive(&entry.name, depth),
        }
    }

    /// Selects a weighted random sound variant for `event_name` using `rng_u32`.
    ///
    /// Matches vanilla 1.8.9 `SoundEventAccessorComposite.cloneEntry`:
    /// draws `target = rng_u32 % total_weight` and walks entries subtracting each entry's weight
    /// until `target < weight`. Nested `"type": "event"` references are resolved recursively.
    pub fn select_sound(&self, event_name: &str, rng_u32: u32) -> Option<SelectedSound> {
        let def = self.get(event_name)?;
        let total = self.event_weight_recursive(event_name, 0);
        if total == 0 {
            return None;
        }
        let target = u64::from(rng_u32) % total;
        self.select_with_target(def, target, def.category, 0)
    }

    /// Selects a weighted random sound variant while skipping unresolvable `.ogg` `File` entries
    /// whenever at least one valid sibling exists (`SoundHandler.java:115-125`).
    pub fn select_sound_filtered<F>(
        &self,
        event_name: &str,
        rng_u32: u32,
        mut asset_exists: F,
    ) -> Option<SelectedSound>
    where
        F: FnMut(&str) -> bool,
    {
        let def = self.get(event_name)?;
        let valid_total = self.event_weight_filtered(event_name, 0, &mut asset_exists);
        if valid_total == 0 {
            return self.select_sound(event_name, rng_u32);
        }
        let target = u64::from(rng_u32) % valid_total;
        self.select_with_target_filtered(def, target, def.category, 0, &mut asset_exists)
    }

    fn event_weight_filtered<F>(&self, event_name: &str, depth: usize, asset_exists: &mut F) -> u64
    where
        F: FnMut(&str) -> bool,
    {
        if depth >= MAX_EVENT_RECURSION_DEPTH {
            return 0;
        }
        let Some(def) = self.get(event_name) else {
            return 0;
        };
        let mut total = 0u64;
        for entry in &def.sounds {
            let w = match entry.kind {
                SoundEntryType::File => {
                    let key = sound_name_to_asset_key("minecraft", &entry.name);
                    if asset_exists(&key) {
                        u64::from(entry.weight)
                    } else {
                        0
                    }
                }
                SoundEntryType::Event => {
                    self.event_weight_filtered(&entry.name, depth + 1, asset_exists)
                }
            };
            total = total.saturating_add(w);
        }
        total
    }

    fn select_with_target_filtered<F>(
        &self,
        def: &SoundEventDef,
        mut target: u64,
        root_category: SoundCategory,
        depth: usize,
        asset_exists: &mut F,
    ) -> Option<SelectedSound>
    where
        F: FnMut(&str) -> bool,
    {
        if depth >= MAX_EVENT_RECURSION_DEPTH {
            return None;
        }
        for entry in &def.sounds {
            let weight = match entry.kind {
                SoundEntryType::File => {
                    let key = sound_name_to_asset_key("minecraft", &entry.name);
                    if asset_exists(&key) {
                        u64::from(entry.weight)
                    } else {
                        0
                    }
                }
                SoundEntryType::Event => {
                    self.event_weight_filtered(&entry.name, depth + 1, asset_exists)
                }
            };
            if weight == 0 {
                continue;
            }
            if target < weight {
                return match entry.kind {
                    SoundEntryType::File => Some(SelectedSound {
                        asset_key: sound_name_to_asset_key("minecraft", &entry.name),
                        name: entry.name.clone(),
                        volume: entry.volume,
                        pitch: entry.pitch,
                        stream: entry.stream,
                        category: root_category,
                    }),
                    SoundEntryType::Event => {
                        let nested_def = self.get(&entry.name)?;
                        let mut selected = self.select_with_target_filtered(
                            nested_def,
                            target,
                            root_category,
                            depth + 1,
                            asset_exists,
                        )?;
                        selected.volume *= entry.volume;
                        selected.pitch *= entry.pitch;
                        selected.stream |= entry.stream;
                        Some(selected)
                    }
                };
            }
            target -= weight;
        }
        None
    }

    fn select_with_target(
        &self,
        def: &SoundEventDef,
        mut target: u64,
        root_category: SoundCategory,
        depth: usize,
    ) -> Option<SelectedSound> {
        if depth >= MAX_EVENT_RECURSION_DEPTH {
            return None;
        }
        for entry in &def.sounds {
            let weight = self.entry_weight(entry, depth + 1);
            if weight == 0 {
                continue;
            }
            if target < weight {
                return match entry.kind {
                    SoundEntryType::File => Some(SelectedSound {
                        asset_key: sound_name_to_asset_key("minecraft", &entry.name),
                        name: entry.name.clone(),
                        volume: entry.volume,
                        pitch: entry.pitch,
                        stream: entry.stream,
                        category: root_category,
                    }),
                    SoundEntryType::Event => {
                        let nested_def = self.get(&entry.name)?;
                        let mut selected =
                            self.select_with_target(nested_def, target, root_category, depth + 1)?;
                        selected.volume *= entry.volume;
                        selected.pitch *= entry.pitch;
                        selected.stream |= entry.stream;
                        Some(selected)
                    }
                };
            }
            target -= weight;
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_1_8_asset_index_and_resolves_object_paths() {
        let json = r#"{
            "objects": {
                "minecraft/sounds/dig/stone1.ogg": {
                    "hash": "c52e7e5f29c82008b153c563a2a197c9f3f89894",
                    "size": 57282
                },
                "minecraft/sounds.json": {
                    "hash": "ab1234567890abcdef1234567890abcdef123456",
                    "size": 102400
                }
            }
        }"#;

        let index = AssetIndex::from_json(json).expect("valid 1.8.json");
        assert_eq!(index.len(), 2);

        let obj = index
            .get("minecraft/sounds/dig/stone1.ogg")
            .expect("entry present");
        assert_eq!(obj.hash, "c52e7e5f29c82008b153c563a2a197c9f3f89894");
        assert_eq!(obj.size, 57282);

        let resolved = index
            .resolve_object_path("assets", "minecraft/sounds/dig/stone1.ogg")
            .expect("path resolved");
        assert_eq!(
            resolved,
            PathBuf::from("assets")
                .join("objects")
                .join("c5")
                .join("c52e7e5f29c82008b153c563a2a197c9f3f89894")
        );

        let by_sound_name = index
            .resolve_sound_path("assets", "dig/stone1")
            .expect("sound name resolved");
        assert_eq!(by_sound_name, resolved);
    }

    #[test]
    fn rejects_malformed_asset_hash() {
        let bad = r#"{
            "objects": {
                "minecraft/sounds/bad.ogg": {
                    "hash": "../escape",
                    "size": 12
                }
            }
        }"#;
        assert!(matches!(
            AssetIndex::from_json(bad),
            Err(AudioError::InvalidAssetHash { .. })
        ));
    }

    #[test]
    fn parses_sounds_json_strings_and_weighted_objects() {
        let json = r#"{
            "dig.stone": {
                "category": "block",
                "sounds": [
                    "dig/stone1",
                    {
                        "name": "dig/stone2",
                        "volume": 0.8,
                        "pitch": 1.1,
                        "weight": 3,
                        "type": "file",
                        "stream": false
                    }
                ]
            },
            "music.menu": {
                "category": "music",
                "replace": true,
                "sounds": [
                    {
                        "name": "music/menu/menu1",
                        "stream": true
                    }
                ]
            }
        }"#;

        let registry = SoundRegistry::from_json(json).expect("valid sounds.json");
        assert_eq!(registry.len(), 2);
        assert_eq!(registry.total_weight("dig.stone"), 4);

        // Weight distribution: stone1 has [0], stone2 has [1, 2, 3].
        let s0 = registry.select_sound("dig.stone", 0).unwrap();
        assert_eq!(s0.name, "dig/stone1");
        assert_eq!(s0.asset_key, "minecraft/sounds/dig/stone1.ogg");
        assert_eq!(s0.volume, 1.0);
        assert_eq!(s0.pitch, 1.0);
        assert_eq!(s0.category, SoundCategory::Blocks);
        assert!(!s0.stream);

        for rng in 1..=3 {
            let s = registry.select_sound("dig.stone", rng).unwrap();
            assert_eq!(s.name, "dig/stone2");
            assert_eq!(s.volume, 0.8);
            assert_eq!(s.pitch, 1.1);
            assert_eq!(s.category, SoundCategory::Blocks);
        }

        // Wrapping modulo total weight (4 % 4 == 0 => stone1).
        let wrapped = registry.select_sound("minecraft:dig.stone", 4).unwrap();
        assert_eq!(wrapped.name, "dig/stone1");

        let menu = registry.select_sound("music.menu", 99).unwrap();
        assert!(menu.stream);
        assert_eq!(menu.category, SoundCategory::Music);
    }

    #[test]
    fn supports_resource_pack_replace_and_nested_event_entries() {
        let base = r#"{
            "step.stone": {
                "category": "neutral",
                "sounds": ["step/stone1", "step/stone2"]
            },
            "mob.golem.step": {
                "category": "neutral",
                "sounds": [
                    { "name": "step.stone", "type": "event", "pitch": 0.7 }
                ]
            }
        }"#;
        let overlay = r#"{
            "step.stone": {
                "category": "neutral",
                "replace": false,
                "sounds": ["step/stone3"]
            }
        }"#;

        let mut registry = SoundRegistry::from_json(base).unwrap();
        registry.load_json(overlay).unwrap();
        assert_eq!(registry.total_weight("step.stone"), 3);
        assert_eq!(registry.total_weight("mob.golem.step"), 3);

        let nested = registry.select_sound("mob.golem.step", 2).unwrap();
        assert_eq!(nested.name, "step/stone3");
        assert!((nested.pitch - 0.7).abs() < 1e-6);

        let replace_overlay = r#"{
            "step.stone": {
                "category": "block",
                "replace": true,
                "sounds": ["step/custom"]
            }
        }"#;
        registry.load_json(replace_overlay).unwrap();
        assert_eq!(registry.total_weight("step.stone"), 1);
        let replaced = registry.select_sound("step.stone", 0).unwrap();
        assert_eq!(replaced.name, "step/custom");
        assert_eq!(replaced.category, SoundCategory::Blocks);
    }

    #[test]
    fn rejects_invalid_sound_entry_parameters_and_guards_cycles() {
        let zero_weight = r#"{
            "bad.event": {
                "sounds": [{ "name": "a/b", "weight": 0 }]
            }
        }"#;
        assert!(matches!(
            SoundRegistry::from_json(zero_weight),
            Err(AudioError::InvalidSoundEntry { .. })
        ));

        let bad_vol = r#"{
            "bad.event": {
                "sounds": [{ "name": "a/b", "volume": 0.0 }]
            }
        }"#;
        assert!(matches!(
            SoundRegistry::from_json(bad_vol),
            Err(AudioError::InvalidSoundEntry { .. })
        ));

        let bad_pitch = r#"{
            "bad.event": {
                "sounds": [{ "name": "a/b", "pitch": -0.5 }]
            }
        }"#;
        assert!(matches!(
            SoundRegistry::from_json(bad_pitch),
            Err(AudioError::InvalidSoundEntry { .. })
        ));

        let cyclic = r#"{
            "loop.a": { "sounds": [{ "name": "loop.b", "type": "event" }] },
            "loop.b": { "sounds": [{ "name": "loop.a", "type": "event" }] }
        }"#;
        let registry = SoundRegistry::from_json(cyclic).unwrap();
        assert_eq!(registry.total_weight("loop.a"), 0);
        assert!(registry.select_sound("loop.a", 0).is_none());
    }

    #[test]
    fn prunes_missing_ogg_entries_when_valid_siblings_exist() {
        let json = r#"{
            "dig.stone": {
                "category": "block",
                "sounds": ["dig/stone1", "dig/stone2_missing", "dig/stone3_missing"]
            },
            "dig.all_missing": {
                "category": "block",
                "sounds": ["dig/none1", "dig/none2"]
            }
        }"#;

        let mut registry = SoundRegistry::from_json(json).unwrap();
        assert_eq!(registry.total_weight("dig.stone"), 3);

        // Filtered selection avoids missing siblings even before explicit pruning.
        for rng in 0..16 {
            let picked = registry
                .select_sound_filtered("dig.stone", rng, |k| k == "minecraft/sounds/dig/stone1.ogg")
                .expect("valid sibling picked");
            assert_eq!(picked.name, "dig/stone1");
        }

        // prune_missing_entries removes missing entries ONLY when valid siblings exist.
        let pruned = registry.prune_missing_entries(|k| k == "minecraft/sounds/dig/stone1.ogg");
        assert_eq!(pruned, 2);
        assert_eq!(registry.total_weight("dig.stone"), 1);
        for rng in 0..8 {
            assert_eq!(
                registry.select_sound("dig.stone", rng).unwrap().name,
                "dig/stone1"
            );
        }
        // All-missing event retains its entries so fallback / MissingAsset checks still work.
        assert_eq!(registry.total_weight("dig.all_missing"), 2);

        // Strict pruning clears all-missing events too.
        let strict_pruned =
            registry.prune_all_missing_entries(|k| k == "minecraft/sounds/dig/stone1.ogg");
        assert_eq!(strict_pruned, 2);
        assert_eq!(registry.total_weight("dig.all_missing"), 0);
    }
}
