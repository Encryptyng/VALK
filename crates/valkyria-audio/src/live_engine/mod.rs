//! Complete clean-room Minecraft 1.8.9 live audio engine facade.
//!
//! Combines:
//! - Official 1.8.9 `assets/indexes/1.8.json` + `sounds.json` loading with graceful fallback
//!   to built-in procedural synth tones when external `.minecraft/assets/objects` is absent.
//! - True `O(1)` LRU cache for decoded OGG Vorbis and synthesized [`PcmClip`]s.
//! - Full 9-category vanilla 1.8.9 volume table (`category * master` linear attenuation).
//! - Complete material-to-sound-group table for all 198 Minecraft 1.8.9 blocks (`0..=197`).
//! - Double-precision listener tracking with 1.8.9 3D rolloff and equal-power stereo panning.
//! - Always-available headless stereo mixer pump ([`LiveSoundEngine::mix_frame`]) plus an
//!   optional real-time `cpal` hardware playback thread gated behind `#[cfg(feature = "live-output")]`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::decode::{decode_ogg_vorbis, load_ogg_file};
use crate::index::{AssetIndex, AudioError, SoundRegistry};
use crate::mixer::{PcmClip, SoundMixer, VoiceId, VoiceParams};
use crate::pack_zip::{PackSoundSource, scan_resource_pack_audio};
use crate::spatial::{
    ListenerPose, SoundCategory, SoundRequest, SpatialParams, compute_relative_stereo_gain,
    compute_spatial_params, default_category_volumes, normalized_pitch, normalized_volume,
    rolloff_distance,
};

#[cfg(feature = "live-output")]
use crate::engine::LiveAudioOutput;

/// Default output mixer sample rate in Hz.
pub const DEFAULT_SAMPLE_RATE: u32 = 48_000;

/// Sample rate used when synthesizing procedural fallback clips.
pub const SYNTH_SAMPLE_RATE: u32 = 44_100;

/// Default maximum number of decoded/synthesized clips retained in the LRU cache.
pub const DEFAULT_CLIP_CACHE_CAPACITY: usize = 256;

mod block_sounds;
mod fallback_synth;

#[cfg(test)]
mod tests;

pub use block_sounds::{BLOCK_ID_COUNT, BLOCK_SOUND_GROUPS, BlockSoundGroup, block_sound_group};
pub use fallback_synth::{FallbackPatch, classify_fallback_patch, synthesize_fallback_clip};
/// Default PRNG seed for deterministic weighted variant selection and subtle pitch jitter.
const DEFAULT_RNG_SEED: u64 = 0x517C_C1B7_2722_0A95;

// ============================================================================
// Category Volume Table
// ============================================================================

/// Full Minecraft 1.8.9 9-category volume table with exact linear attenuation (`category * master`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CategoryVolumes {
    values: [f32; SoundCategory::COUNT],
}

impl Default for CategoryVolumes {
    #[inline]
    fn default() -> Self {
        Self::new()
    }
}

impl CategoryVolumes {
    /// Creates a volume table with all 9 vanilla categories initialized to `1.0`.
    #[inline]
    pub const fn new() -> Self {
        Self {
            values: default_category_volumes(),
        }
    }

    /// Creates a volume table from a raw `[f32; 9]` array (sanitizing each channel to `[0.0, 1.0]`).
    pub fn from_array(raw: [f32; SoundCategory::COUNT]) -> Self {
        let mut values = [0.0; SoundCategory::COUNT];
        let mut i = 0;
        while i < SoundCategory::COUNT {
            values[i] = sanitize_unit_volume(raw[i]);
            i += 1;
        }
        Self { values }
    }

    /// Returns the underlying `[f32; 9]` slice compatible with `crate::spatial` functions.
    #[inline]
    pub const fn as_array(&self) -> &[f32; SoundCategory::COUNT] {
        &self.values
    }

    /// Gets the raw slider volume `[0.0, 1.0]` for `category`.
    #[inline]
    pub const fn get(&self, category: SoundCategory) -> f32 {
        self.values[category.index()]
    }

    /// Sets the slider volume for `category` (clamped to `[0.0, 1.0]`; NaN becomes `0.0`).
    #[inline]
    pub fn set(&mut self, category: SoundCategory, volume: f32) {
        self.values[category.index()] = sanitize_unit_volume(volume);
    }

    /// Returns the effective linear gain for `category`:
    /// - `Master`: `master` (applied once, never squared)
    /// - All other categories: `category * master`
    #[inline]
    pub fn effective_volume(&self, category: SoundCategory) -> f32 {
        let master = self.values[SoundCategory::Master.index()];
        if category == SoundCategory::Master {
            master
        } else {
            self.values[category.index()] * master
        }
    }

    /// Master volume slider `[0.0, 1.0]`.
    #[inline]
    pub const fn master(&self) -> f32 {
        self.get(SoundCategory::Master)
    }

    /// Sets Master volume slider `[0.0, 1.0]`.
    #[inline]
    pub fn set_master(&mut self, volume: f32) {
        self.set(SoundCategory::Master, volume);
    }

    /// Music volume slider `[0.0, 1.0]`.
    #[inline]
    pub const fn music(&self) -> f32 {
        self.get(SoundCategory::Music)
    }

    /// Sets Music volume slider `[0.0, 1.0]`.
    #[inline]
    pub fn set_music(&mut self, volume: f32) {
        self.set(SoundCategory::Music, volume);
    }

    /// Records (Jukebox/Note Blocks) volume slider `[0.0, 1.0]`.
    #[inline]
    pub const fn records(&self) -> f32 {
        self.get(SoundCategory::Records)
    }

    /// Sets Records volume slider `[0.0, 1.0]`.
    #[inline]
    pub fn set_records(&mut self, volume: f32) {
        self.set(SoundCategory::Records, volume);
    }

    /// Weather volume slider `[0.0, 1.0]`.
    #[inline]
    pub const fn weather(&self) -> f32 {
        self.get(SoundCategory::Weather)
    }

    /// Sets Weather volume slider `[0.0, 1.0]`.
    #[inline]
    pub fn set_weather(&mut self, volume: f32) {
        self.set(SoundCategory::Weather, volume);
    }

    /// Blocks volume slider `[0.0, 1.0]`.
    #[inline]
    pub const fn blocks(&self) -> f32 {
        self.get(SoundCategory::Blocks)
    }

    /// Sets Blocks volume slider `[0.0, 1.0]`.
    #[inline]
    pub fn set_blocks(&mut self, volume: f32) {
        self.set(SoundCategory::Blocks, volume);
    }

    /// Hostile creatures volume slider (`SoundCategory::Mobs`, `"hostile"`).
    #[inline]
    pub const fn hostile(&self) -> f32 {
        self.get(SoundCategory::Mobs)
    }

    /// Sets Hostile creatures volume slider (`SoundCategory::Mobs`).
    #[inline]
    pub fn set_hostile(&mut self, volume: f32) {
        self.set(SoundCategory::Mobs, volume);
    }

    /// Neutral/friendly creatures volume slider (`SoundCategory::Animals`, `"neutral"`).
    #[inline]
    pub const fn neutral(&self) -> f32 {
        self.get(SoundCategory::Animals)
    }

    /// Sets Neutral/friendly creatures volume slider (`SoundCategory::Animals`).
    #[inline]
    pub fn set_neutral(&mut self, volume: f32) {
        self.set(SoundCategory::Animals, volume);
    }

    /// Players volume slider `[0.0, 1.0]`.
    #[inline]
    pub const fn players(&self) -> f32 {
        self.get(SoundCategory::Players)
    }

    /// Sets Players volume slider `[0.0, 1.0]`.
    #[inline]
    pub fn set_players(&mut self, volume: f32) {
        self.set(SoundCategory::Players, volume);
    }

    /// Ambient/Environment volume slider `[0.0, 1.0]`.
    #[inline]
    pub const fn ambient(&self) -> f32 {
        self.get(SoundCategory::Ambient)
    }

    /// Sets Ambient/Environment volume slider `[0.0, 1.0]`.
    #[inline]
    pub fn set_ambient(&mut self, volume: f32) {
        self.set(SoundCategory::Ambient, volume);
    }
}

#[inline]
fn sanitize_unit_volume(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

// ============================================================================
// O(1) Decoded PCM Clip LRU Cache
// ============================================================================

#[derive(Debug)]
struct LruNode {
    key: String,
    clip: Arc<PcmClip>,
    prev: Option<usize>,
    next: Option<usize>,
    occupied: bool,
}

/// Bounded `O(1)` Least-Recently-Used cache for decoded OGG Vorbis and synthesized [`PcmClip`]s.
///
/// Prevents re-decoding `.ogg` assets on every footstep, click, or block break while capping
/// resident audio memory.
#[derive(Debug)]
pub struct PcmLruCache {
    capacity: usize,
    map: HashMap<String, usize>,
    nodes: Vec<LruNode>,
    free_list: Vec<usize>,
    head: Option<usize>, // Most recently used
    tail: Option<usize>, // Least recently used
    hits: u64,
    misses: u64,
    evictions: u64,
}

impl PcmLruCache {
    /// Creates a new LRU cache holding at most `capacity` clips.
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity,
            map: HashMap::with_capacity(capacity.min(256)),
            nodes: Vec::with_capacity(capacity.min(256)),
            free_list: Vec::new(),
            head: None,
            tail: None,
            hits: 0,
            misses: 0,
            evictions: 0,
        }
    }

    /// Maximum number of clips retained before evicting least-recently-used entries.
    #[inline]
    pub const fn capacity(&self) -> usize {
        self.capacity
    }

    /// Number of clips currently stored in the cache.
    #[inline]
    pub fn len(&self) -> usize {
        self.map.len()
    }

    /// Returns `true` if the cache contains no clips.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    /// Total cache hits recorded by [`PcmLruCache::get`].
    #[inline]
    pub const fn hits(&self) -> u64 {
        self.hits
    }

    /// Total cache misses recorded by [`PcmLruCache::get`].
    #[inline]
    pub const fn misses(&self) -> u64 {
        self.misses
    }

    /// Total entries evicted due to capacity limits.
    #[inline]
    pub const fn evictions(&self) -> u64 {
        self.evictions
    }

    /// Returns `true` if `key` is currently cached (does not alter recency).
    #[inline]
    pub fn contains(&self, key: &str) -> bool {
        self.map.contains_key(key)
    }

    /// Peeks at a cached clip without updating its recency or hit/miss counters.
    #[inline]
    pub fn peek(&self, key: &str) -> Option<&Arc<PcmClip>> {
        let &idx = self.map.get(key)?;
        Some(&self.nodes[idx].clip)
    }

    /// Fetches `key`, promoting it to most-recently-used on a hit.
    pub fn get(&mut self, key: &str) -> Option<Arc<PcmClip>> {
        if let Some(&idx) = self.map.get(key) {
            self.hits += 1;
            self.move_to_front(idx);
            Some(Arc::clone(&self.nodes[idx].clip))
        } else {
            self.misses += 1;
            None
        }
    }

    /// Inserts or updates `key` with `clip` at the most-recently-used position.
    ///
    /// If the cache is full, evicts and returns the least-recently-used `(key, clip)` pair.
    pub fn insert(&mut self, key: String, clip: Arc<PcmClip>) -> Option<(String, Arc<PcmClip>)> {
        if self.capacity == 0 {
            return None;
        }

        if let Some(&idx) = self.map.get(&key) {
            self.nodes[idx].clip = clip;
            self.move_to_front(idx);
            return None;
        }

        let evicted = if self.map.len() >= self.capacity {
            self.evict_lru()
        } else {
            None
        };

        let idx = if let Some(free_idx) = self.free_list.pop() {
            let node = &mut self.nodes[free_idx];
            node.key = key.clone();
            node.clip = clip;
            node.prev = None;
            node.next = None;
            node.occupied = true;
            free_idx
        } else {
            let new_idx = self.nodes.len();
            self.nodes.push(LruNode {
                key: key.clone(),
                clip,
                prev: None,
                next: None,
                occupied: true,
            });
            new_idx
        };

        self.map.insert(key, idx);
        self.push_front(idx);
        evicted
    }

    /// Resizes the cache capacity, immediately evicting LRU entries if needed.
    pub fn set_capacity(&mut self, new_capacity: usize) {
        self.capacity = new_capacity;
        while self.map.len() > self.capacity {
            if self.evict_lru().is_none() {
                break;
            }
        }
    }

    /// Removes and returns the cached clip for `key`, if present.
    pub fn remove(&mut self, key: &str) -> Option<Arc<PcmClip>> {
        let idx = self.map.remove(key)?;
        self.unlink(idx);
        let clip = Arc::clone(&self.nodes[idx].clip);
        self.nodes[idx].key.clear();
        self.nodes[idx].occupied = false;
        self.free_list.push(idx);
        Some(clip)
    }

    /// Clears all cached clips while preserving configured capacity.
    pub fn clear(&mut self) {
        self.map.clear();
        self.nodes.clear();
        self.free_list.clear();
        self.head = None;
        self.tail = None;
    }

    /// Returns cached keys ordered from most-recently-used to least-recently-used.
    pub fn mru_keys(&self) -> Vec<&str> {
        let mut keys = Vec::with_capacity(self.map.len());
        let mut cur = self.head;
        while let Some(idx) = cur {
            let node = &self.nodes[idx];
            keys.push(node.key.as_str());
            cur = node.next;
        }
        keys
    }

    fn push_front(&mut self, idx: usize) {
        self.nodes[idx].prev = None;
        self.nodes[idx].next = self.head;
        if let Some(old_head) = self.head {
            self.nodes[old_head].prev = Some(idx);
        } else {
            self.tail = Some(idx);
        }
        self.head = Some(idx);
    }

    fn unlink(&mut self, idx: usize) {
        let prev = self.nodes[idx].prev;
        let next = self.nodes[idx].next;

        if let Some(p) = prev {
            self.nodes[p].next = next;
        } else {
            self.head = next;
        }

        if let Some(n) = next {
            self.nodes[n].prev = prev;
        } else {
            self.tail = prev;
        }

        self.nodes[idx].prev = None;
        self.nodes[idx].next = None;
    }

    fn move_to_front(&mut self, idx: usize) {
        if self.head == Some(idx) {
            return;
        }
        self.unlink(idx);
        self.push_front(idx);
    }

    fn evict_lru(&mut self) -> Option<(String, Arc<PcmClip>)> {
        let tail_idx = self.tail?;
        self.unlink(tail_idx);
        let key = std::mem::take(&mut self.nodes[tail_idx].key);
        let clip = Arc::clone(&self.nodes[tail_idx].clip);
        self.nodes[tail_idx].occupied = false;
        self.map.remove(&key);
        self.free_list.push(tail_idx);
        self.evictions += 1;
        Some((key, clip))
    }
}

// ============================================================================
// Optional Real-Time `cpal` Hardware Playback Thread
// ============================================================================

/// Negotiated hardware output stream parameters reported when live output starts.
#[cfg(feature = "live-output")]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LiveOutputInfo {
    pub sample_rate: u32,
    pub channels: u16,
}

#[cfg(feature = "live-output")]
struct LiveAudioThread {
    info: LiveOutputInfo,
    shutdown_tx: Option<std::sync::mpsc::SyncSender<()>>,
    join_handle: Option<std::thread::JoinHandle<()>>,
}

#[cfg(feature = "live-output")]
impl std::fmt::Debug for LiveAudioThread {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LiveAudioThread")
            .field("info", &self.info)
            .field("running", &self.join_handle.is_some())
            .finish()
    }
}

#[cfg(feature = "live-output")]
impl LiveAudioThread {
    fn spawn(mixer: Arc<Mutex<SoundMixer>>) -> Result<Self, AudioError> {
        let (init_tx, init_rx) = std::sync::mpsc::sync_channel::<Result<LiveOutputInfo, AudioError>>(1);
        let (shutdown_tx, shutdown_rx) = std::sync::mpsc::sync_channel::<()>(1);

        let join_handle = std::thread::Builder::new()
            .name("valkyria-audio-live".to_owned())
            .spawn(move || {
                match LiveAudioOutput::start(mixer) {
                    Ok(output) => {
                        let info = LiveOutputInfo {
                            sample_rate: output.sample_rate(),
                            channels: output.channels(),
                        };
                        let _ = init_tx.send(Ok(info));
                        // Keep the cpal::Stream alive until shutdown is signaled.
                        let _ = shutdown_rx.recv();
                        drop(output);
                    }
                    Err(err) => {
                        let _ = init_tx.send(Err(err));
                    }
                }
            })
            .map_err(|err| AudioError::Output(format!("failed to spawn live audio thread: {err}")))?;

        match init_rx.recv() {
            Ok(Ok(info)) => Ok(Self {
                info,
                shutdown_tx: Some(shutdown_tx),
                join_handle: Some(join_handle),
            }),
            Ok(Err(err)) => {
                let _ = join_handle.join();
                Err(err)
            }
            Err(_) => {
                let _ = join_handle.join();
                Err(AudioError::Output(
                    "live audio thread terminated unexpectedly during startup".to_owned(),
                ))
            }
        }
    }

    #[inline]
    const fn info(&self) -> LiveOutputInfo {
        self.info
    }

    fn stop(&mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
        if let Some(handle) = self.join_handle.take() {
            let _ = handle.join();
        }
    }
}

#[cfg(feature = "live-output")]
impl Drop for LiveAudioThread {
    fn drop(&mut self) {
        self.stop();
    }
}

// ============================================================================
// High-Level Live Sound Engine Facade
// ============================================================================

#[derive(Debug, Clone, Copy)]
enum DelaySchedule {
    /// Fires when `LiveSoundEngine.play_time >= trigger_tick` (20 TPS tick schedule).
    AtTick(u64),
    /// Fires when `remaining_secs <= 0.0` (continuous speed-of-sound `distanceDelay` schedule).
    AfterSecs(f32),
}

#[derive(Debug, Clone)]
struct DelayedSound {
    event: String,
    category: SoundCategory,
    pos: Option<[f64; 3]>,
    volume: f32,
    pitch: f32,
    schedule: DelaySchedule,
}

#[derive(Debug, Clone)]
struct EntityLoopSound {
    voice_id: VoiceId,
    event: String,
    category: SoundCategory,
    entry_volume: f32,
    entry_pitch: f32,
}

/// Complete clean-room Minecraft 1.8.9 sound system facade.
///
/// Supports loading official 1.8.9 `assets/indexes/1.8.json` + `sounds.json` with OGG Vorbis
/// decoding and LRU caching, while transparently falling back to procedural synth feedback
/// tones whenever external `.minecraft/assets/objects` is unavailable.
#[derive(Debug)]
pub struct LiveSoundEngine {
    assets_dir: Option<PathBuf>,
    asset_index: AssetIndex,
    base_registry: Option<SoundRegistry>,
    registry: SoundRegistry,
    pack_ogg_overrides: HashMap<String, PackSoundSource>,
    clip_cache: PcmLruCache,
    volumes: CategoryVolumes,
    listener_pos: [f64; 3],
    listener_yaw_deg: f32,
    listener_pitch_deg: f32,
    mixer: Arc<Mutex<SoundMixer>>,
    fallback_enabled: bool,
    rng_state: u64,
    play_time: u64,
    tick_accum_secs: f32,
    delayed_sounds: Vec<DelayedSound>,
    entity_loop_sounds: HashMap<(i32, u8), EntityLoopSound>,
    #[cfg(feature = "live-output")]
    live_thread: Option<LiveAudioThread>,
}

impl LiveSoundEngine {
    /// Creates a new [`LiveSoundEngine`] with explicit asset configuration and mixer sample rate.
    ///
    /// Procedural fallback synthesis is disabled by default so unmatched or missing sound events
    /// log a warning and stay silent (matching vanilla 1.8.9 `SoundManager.java:248-253`).
    pub fn new(
        assets_dir: Option<PathBuf>,
        asset_index: AssetIndex,
        registry: SoundRegistry,
        output_sample_rate: u32,
    ) -> Self {
        Self {
            assets_dir,
            asset_index,
            base_registry: None,
            registry,
            pack_ogg_overrides: HashMap::new(),
            clip_cache: PcmLruCache::new(DEFAULT_CLIP_CACHE_CAPACITY),
            volumes: CategoryVolumes::new(),
            listener_pos: [0.0; 3],
            listener_yaw_deg: 0.0,
            listener_pitch_deg: 0.0,
            mixer: Arc::new(Mutex::new(SoundMixer::new(output_sample_rate.max(8_000)))),
            fallback_enabled: false,
            rng_state: DEFAULT_RNG_SEED,
            play_time: 0,
            tick_accum_secs: 0.0,
            delayed_sounds: Vec::new(),
            entity_loop_sounds: HashMap::new(),
            #[cfg(feature = "live-output")]
            live_thread: None,
        }
    }

    /// Creates a self-contained [`LiveSoundEngine`] at `48_000 Hz` with procedural fallback tone
    /// synthesis explicitly enabled (primarily for unit tests without external Minecraft assets).
    pub fn with_fallback_tones() -> Self {
        Self::with_fallback_tones_at(DEFAULT_SAMPLE_RATE)
    }

    /// Creates a self-contained [`LiveSoundEngine`] at `output_sample_rate` Hz with procedural
    /// fallback tone synthesis explicitly enabled.
    pub fn with_fallback_tones_at(output_sample_rate: u32) -> Self {
        Self::new(
            None,
            AssetIndex::default(),
            SoundRegistry::new(),
            output_sample_rate,
        )
        .with_fallback_enabled(true)
    }

    /// Loads `<assets_dir>/indexes/<index_name>.json` and `minecraft/sounds.json` from disk.
    pub fn from_assets_dir(
        assets_dir: impl AsRef<Path>,
        index_name: &str,
        output_sample_rate: u32,
    ) -> Result<Self, AudioError> {
        let assets_dir = assets_dir.as_ref();
        let index_path = assets_dir
            .join("indexes")
            .join(format!("{index_name}.json"));
        let index_json = std::fs::read_to_string(&index_path)?;
        let asset_index = AssetIndex::from_json(&index_json)?;

        let sounds_json_key = "minecraft/sounds.json";
        let sounds_path = asset_index
            .resolve_object_path(assets_dir, sounds_json_key)
            .ok_or_else(|| AudioError::MissingAsset {
                key: sounds_json_key.to_owned(),
            })?;
        let sounds_json = std::fs::read_to_string(&sounds_path)?;
        let base_registry = SoundRegistry::from_json(&sounds_json)?;
        let mut active_registry = base_registry.clone();
        active_registry.prune_missing_entries(|key| {
            asset_index
                .resolve_object_path(assets_dir, key)
                .is_some_and(|p| p.is_file())
        });

        let mut engine = Self::new(
            Some(assets_dir.to_path_buf()),
            asset_index,
            active_registry,
            output_sample_rate,
        );
        engine.base_registry = Some(base_registry);
        Ok(engine)
    }

    /// Attempts to load external 1.8.9 assets from `assets_dir`; if absent or invalid,
    /// logs a warning and returns a silent engine (`fallback_enabled: false`, matching vanilla
    /// 1.8.9 `SoundManager.java:248-253`).
    pub fn from_assets_dir_or_fallback(
        assets_dir: impl AsRef<Path>,
        index_name: &str,
        output_sample_rate: u32,
    ) -> Self {
        let assets_dir = assets_dir.as_ref();
        match Self::from_assets_dir(assets_dir, index_name, output_sample_rate) {
            Ok(engine) => engine,
            Err(err) => {
                eprintln!(
                    "[valkyria-audio] WARN: failed to load 1.8.9 audio assets from '{}' (index '{index_name}'): {err}; staying silent (procedural fallback disabled by default)",
                    assets_dir.display()
                );
                Self::new(
                    None,
                    AssetIndex::default(),
                    SoundRegistry::new(),
                    output_sample_rate,
                )
            }
        }
    }

    /// Configures the decoded PCM clip LRU cache capacity (builder style).
    pub fn with_cache_capacity(mut self, capacity: usize) -> Self {
        self.clip_cache.set_capacity(capacity);
        self
    }

    /// Enables or disables procedural fallback tone synthesis (builder style).
    pub fn with_fallback_enabled(mut self, enabled: bool) -> Self {
        self.fallback_enabled = enabled;
        self
    }

    /// Enables or disables procedural fallback tone synthesis at runtime.
    #[inline]
    pub fn set_fallback_enabled(&mut self, enabled: bool) {
        self.fallback_enabled = enabled;
    }

    /// Returns `true` when procedural fallback tones are enabled.
    #[inline]
    pub const fn fallback_enabled(&self) -> bool {
        self.fallback_enabled
    }

    /// Returns `true` if external asset directory + index metadata were loaded.
    #[inline]
    pub fn has_external_assets(&self) -> bool {
        self.assets_dir.is_some() && !self.asset_index.is_empty()
    }

    /// Sets the deterministic PRNG seed used for sound variant selection.
    #[inline]
    pub fn set_rng_seed(&mut self, seed: u64) {
        self.rng_state = if seed == 0 { DEFAULT_RNG_SEED } else { seed };
    }

    /// Returns a reference to the loaded [`AssetIndex`].
    #[inline]
    pub fn asset_index(&self) -> &AssetIndex {
        &self.asset_index
    }

    /// Returns a reference to the loaded [`SoundRegistry`].
    #[inline]
    pub fn registry(&self) -> &SoundRegistry {
        &self.registry
    }

    /// Returns a mutable reference to the [`SoundRegistry`] (e.g. for resource pack overlays).
    #[inline]
    pub fn registry_mut(&mut self) -> &mut SoundRegistry {
        &mut self.registry
    }

    /// Reloads active resource pack audio overlays (`F3+S` / resource pack switch),
    /// matching vanilla `SoundHandler.onResourceManagerReload` (`SoundHandler.java:58-78`):
    ///
    /// 1. Stops all currently playing sounds (`reloadSoundSystem -> stopAllSounds`).
    /// 2. Scans each pack in `pack_paths` (**highest priority first** — supports both `.zip`/`.jar`
    ///    archives and unzipped directory packs, including single-folder wrapper roots).
    /// 3. Merges each pack's `assets/<domain>/sounds.json` onto the base vanilla registry in
    ///    lowest-to-highest priority order (respecting `"replace": true/false`).
    /// 4. Overlays pack `assets/<domain>/sounds/**/*.ogg` assets on top of vanilla objects,
    ///    pruning unresolvable `.ogg` siblings (`SoundHandler.java:115-125`).
    /// 5. Clears cached decoded `.ogg` PCM buffers in the LRU cache for every previously or newly
    ///    overridden sound asset so updated resource pack sounds play immediately.
    ///
    /// Returns the number of active `.ogg` sound asset overrides loaded from `pack_paths`.
    pub fn reload_resource_pack_sounds(&mut self, pack_paths: &[PathBuf]) -> usize {
        if self.base_registry.is_none() {
            self.base_registry = Some(self.registry.clone());
        }

        // Exact SoundHandler.java:59: reload stops all active sounds before rebuilding registry.
        self.stop_all();
        self.reap_finished();

        let old_override_keys: Vec<String> = self.pack_ogg_overrides.keys().cloned().collect();

        // Scan packs highest-priority first; invalid or missing packs warn and skip gracefully.
        let mut scanned_packs = Vec::with_capacity(pack_paths.len());
        for path in pack_paths {
            match scan_resource_pack_audio(path) {
                Ok(pack) => scanned_packs.push(pack),
                Err(err) => {
                    eprintln!(
                        "[valkyria-audio] WARN: failed to scan resource pack audio '{}': {err}",
                        path.display()
                    );
                }
            }
        }

        // 1. Highest-priority pack wins for each overridden `.ogg` logical asset key.
        let mut new_overrides: HashMap<String, PackSoundSource> = HashMap::new();
        for pack in &scanned_packs {
            for (asset_key, source) in &pack.ogg_files {
                new_overrides
                    .entry(asset_key.clone())
                    .or_insert_with(|| source.clone());
            }
        }

        // 2. Merge `sounds.json` layers from base vanilla -> lowest-priority pack -> highest-priority pack.
        let mut merged_registry = self
            .base_registry
            .clone()
            .unwrap_or_else(SoundRegistry::new);
        for pack in scanned_packs.iter().rev() {
            for (domain, json) in &pack.sounds_jsons {
                if let Err(err) = merged_registry.load_json_for_domain(domain, json) {
                    eprintln!(
                        "[valkyria-audio] WARN: invalid resource pack sounds.json in domain '{domain}': {err}"
                    );
                }
            }
        }

        // 3. Prune missing `.ogg` variants when valid siblings exist (`SoundHandler.java:115-125`).
        let assets_dir_ref = self.assets_dir.as_deref();
        let asset_index_ref = &self.asset_index;
        merged_registry.prune_missing_entries(|key| {
            new_overrides.contains_key(key)
                || assets_dir_ref
                    .and_then(|dir| asset_index_ref.resolve_object_path(dir, key))
                    .is_some_and(|p| p.is_file())
        });

        // 4. Evict cached decoded PCM buffers for every previously or newly overridden `.ogg` key.
        for key in &old_override_keys {
            self.clip_cache.remove(key);
        }
        for key in new_overrides.keys() {
            self.clip_cache.remove(key);
        }

        let count = new_overrides.len();
        self.pack_ogg_overrides = new_overrides;
        self.registry = merged_registry;
        count
    }

    /// Number of `.ogg` sound assets currently overridden by active resource packs.
    #[inline]
    pub fn pack_override_count(&self) -> usize {
        self.pack_ogg_overrides.len()
    }

    /// Returns `true` if `asset_key` (e.g. `"minecraft/sounds/dig/stone1.ogg"`) is currently
    /// overridden by an active resource pack.
    #[inline]
    pub fn has_pack_override(&self, asset_key: &str) -> bool {
        self.pack_ogg_overrides.contains_key(asset_key)
    }

    /// Returns a shared handle to the internal [`SoundMixer`].
    #[inline]
    pub fn mixer(&self) -> Arc<Mutex<SoundMixer>> {
        Arc::clone(&self.mixer)
    }

    /// Returns the current output sample rate of the internal [`SoundMixer`].
    pub fn sample_rate(&self) -> u32 {
        let mixer = self
            .mixer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        mixer.sample_rate()
    }

    // ------------------------------------------------------------------------
    // Listener & Spatialization
    // ------------------------------------------------------------------------

    /// Updates the 3D listener position (double precision world coordinates) and Euler view angles.
    ///
    /// Immediately reaps finished voices and recomputes stereo panning and attenuation for all
    /// active positional 3D voices so turning or moving dynamically spatializes playing sounds.
    pub fn update_listener(&mut self, pos: [f64; 3], yaw_deg: f32, pitch_deg: f32) {
        self.listener_pos = pos;
        self.listener_yaw_deg = yaw_deg;
        self.listener_pitch_deg = pitch_deg;
        let mut mixer = self
            .mixer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        mixer.reap_finished();
        mixer.update_listener(pos, yaw_deg, pitch_deg, self.volumes.as_array());
    }

    /// Current listener world position in double precision.
    #[inline]
    pub const fn listener_pos(&self) -> [f64; 3] {
        self.listener_pos
    }

    /// Current listener pose truncated to `f32` world coordinates.
    #[inline]
    pub const fn listener_pose(&self) -> ListenerPose {
        ListenerPose::new(
            [
                self.listener_pos[0] as f32,
                self.listener_pos[1] as f32,
                self.listener_pos[2] as f32,
            ],
            self.listener_yaw_deg,
            self.listener_pitch_deg,
        )
    }

    /// Computes full 1.8.9 [`SpatialParams`] relative to the current listener pose.
    ///
    /// Relative position offsets are subtracted in `f64` before casting to `f32`, preserving
    /// accurate 3D panning even at very large world coordinates.
    pub fn compute_spatial(
        &self,
        category: SoundCategory,
        pos: Option<[f64; 3]>,
        volume: f32,
        pitch: f32,
    ) -> SpatialParams {
        let origin_listener = ListenerPose::new([0.0, 0.0, 0.0], self.listener_yaw_deg, self.listener_pitch_deg);
        let rel_pos = pos.map(|p| {
            [
                (p[0] - self.listener_pos[0]) as f32,
                (p[1] - self.listener_pos[1]) as f32,
                (p[2] - self.listener_pos[2]) as f32,
            ]
        });
        let req = match rel_pos {
            Some(rp) => SoundRequest::positional("", rp, volume, pitch, category),
            None => SoundRequest::non_positional("", volume, pitch, category),
        };
        compute_spatial_params(&origin_listener, &req, self.volumes.as_array())
    }

    // ------------------------------------------------------------------------
    // Category Volume Control
    // ------------------------------------------------------------------------

    /// Returns the full 9-category volume table.
    #[inline]
    pub const fn category_volumes(&self) -> &CategoryVolumes {
        &self.volumes
    }

    /// Replaces the entire category volume table and immediately updates all active voice gains.
    pub fn set_category_volumes(&mut self, volumes: CategoryVolumes) {
        self.volumes = volumes;
        self.sync_active_voice_volumes();
    }

    /// Gets the raw slider value `[0.0, 1.0]` for `category`.
    #[inline]
    pub const fn category_volume(&self, category: SoundCategory) -> f32 {
        self.volumes.get(category)
    }

    /// Sets the slider value `[0.0, 1.0]` for `category` and immediately recomputes gains for
    /// all active voices (stopping any voice whose effective gain reaches `0.0`).
    pub fn set_category_volume(&mut self, category: SoundCategory, volume: f32) {
        self.volumes.set(category, volume);
        self.sync_active_voice_volumes();
    }

    /// Returns the effective linear gain (`category * master`, or `master` for `Master`).
    #[inline]
    pub fn effective_category_volume(&self, category: SoundCategory) -> f32 {
        self.volumes.effective_volume(category)
    }

    /// Gets the Master volume slider `[0.0, 1.0]`.
    #[inline]
    pub const fn master_volume(&self) -> f32 {
        self.volumes.master()
    }

    /// Sets the Master volume slider `[0.0, 1.0]` and immediately updates all active voice gains.
    pub fn set_master_volume(&mut self, volume: f32) {
        self.volumes.set_master(volume);
        self.sync_active_voice_volumes();
    }

    fn sync_active_voice_volumes(&mut self) {
        // Exact vanilla SoundHandler.setSoundLevel (`SoundHandler.java:192-198`):
        // Setting Master <= 0.0 stops ALL currently active sounds (including music & records).
        if self.volumes.master() <= 0.0 {
            self.stop_all();
            let mut mixer = self
                .mixer
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            mixer.reap_finished();
            return;
        }
        let mut mixer = self
            .mixer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        mixer.update_category_volumes(
            self.listener_pos,
            self.listener_yaw_deg,
            self.listener_pitch_deg,
            self.volumes.as_array(),
        );
        mixer.reap_finished();
    }

    // ------------------------------------------------------------------------
    // High-Level Sound Playback API
    // ------------------------------------------------------------------------

    /// Plays a Minecraft 1.8.9 sound event with full 3D spatialization, category attenuation,
    /// decoded clip LRU caching, and graceful procedural fallback synthesis.
    ///
    /// When `name` is present in `sounds.json`, its parsed `category` takes precedence over the
    /// caller-supplied `category` (falling back to `category` only if the event is absent from
    /// `sounds.json`). Missing streaming music/record `.ogg` assets skip cleanly without playing
    /// a synthetic 620 Hz fallback tone.
    ///
    /// Returns `None` if the sound is muted, attenuated to silence (e.g. beyond rolloff distance),
    /// unavailable with fallback disabled (or streaming asset missing), or all mixer voice slots
    /// are busy.
    pub fn play_sound_event(
        &mut self,
        name: &str,
        category: SoundCategory,
        pos: Option<[f64; 3]>,
        volume: f32,
        pitch: f32,
    ) -> Option<VoiceId> {
        self.play_sound_event_internal(name, category, pos, volume, pitch, None, true)
    }

    fn play_sound_event_internal(
        &mut self,
        name: &str,
        category: SoundCategory,
        pos: Option<[f64; 3]>,
        volume: f32,
        pitch: f32,
        record_pos: Option<[i32; 3]>,
        allow_fallback: bool,
    ) -> Option<VoiceId> {
        if name.is_empty() {
            return None;
        }

        let rng = self.next_rng_u32();
        let selected = self.registry.select_sound(name, rng);
        let effective_category = selected.as_ref().map_or(category, |sel| sel.category);

        let sel_vol = selected.as_ref().map_or(1.0, |sel| sel.volume);
        let pre_atten_vol =
            normalized_volume(volume, sel_vol, effective_category, self.volumes.as_array());
        if pre_atten_vol <= 0.0 {
            return None;
        }
        let spatial = self.compute_spatial(effective_category, pos, volume, pitch);
        let is_streaming = is_streaming_music_or_record_event(name)
            || selected.as_ref().is_some_and(|sel| sel.stream);
        // Vanilla `SoundManager.playSound` (`SoundManager.java:262`): streaming tracks (records/music)
        // always create a voice even when started outside rolloff so they fade in when approaching!
        if !is_streaming && record_pos.is_none() && spatial.left_gain <= 0.0 && spatial.right_gain <= 0.0 {
            return None;
        }
        let permit_fallback =
            allow_fallback && !is_streaming && effective_category != SoundCategory::Music;

        let (left_gain, right_gain, final_pitch, base_volume, clip) = if let Some(sel) = selected {
            let mut lg = spatial.left_gain;
            let mut rg = spatial.right_gain;
            if (sel.volume - 1.0).abs() > f32::EPSILON {
                let base =
                    normalized_volume(volume, 1.0, effective_category, self.volumes.as_array());
                if base > 0.0 {
                    let scaled = normalized_volume(
                        volume,
                        sel.volume,
                        effective_category,
                        self.volumes.as_array(),
                    );
                    let ratio = scaled / base;
                    lg *= ratio;
                    rg *= ratio;
                }
            }
            if !is_streaming && record_pos.is_none() && lg <= 0.0 && rg <= 0.0 {
                return None;
            }

            let resolved_pitch = normalized_pitch(pitch, sel.pitch);
            let bv = sanitize_unit_volume(volume * sel.volume);

            if is_streaming {
                // If caller explicitly precached the track, play synchronously without modifying
                // LRU recency; otherwise decode multi-minute music/record OGGs off the 20 TPS main
                // thread and bypass the short-SFX LRU cache so music never stalls ticks or evicts SFX.
                if let Some(precached) = self.clip_cache.peek(&sel.asset_key).cloned() {
                    (lg, rg, resolved_pitch, bv, precached)
                } else {
                    let stream_source = if let Some(pack_src) =
                        self.pack_ogg_overrides.get(&sel.asset_key).cloned()
                    {
                        match &pack_src {
                            PackSoundSource::DiskPath(p) if !p.is_file() => return None,
                            _ => pack_src,
                        }
                    } else {
                        let assets_dir = self.assets_dir.as_ref()?;
                        let path = self
                            .asset_index
                            .resolve_object_path(assets_dir, &sel.asset_key)?;
                        if !path.is_file() {
                            return None;
                        }
                        PackSoundSource::DiskPath(path)
                    };
                    let placeholder = PcmClip::mono(Vec::<f32>::new(), DEFAULT_SAMPLE_RATE);
                    let voice = VoiceParams::new(placeholder, lg, rg, resolved_pitch)
                        .with_category(effective_category)
                        .with_base_volume(bv)
                        .with_position(pos)
                        .with_rolloff(rolloff_distance(volume))
                        .with_record_pos(record_pos);
                    let voice_id = {
                        let mut mixer = self
                            .mixer
                            .lock()
                            .unwrap_or_else(|poisoned| poisoned.into_inner());
                        mixer.reap_finished();
                        mixer.reserve_streaming_voice(voice)?
                    };
                    let mixer_ref = Arc::clone(&self.mixer);
                    let spawn_res = std::thread::Builder::new()
                        .name("valkyria-audio-stream-decode".to_owned())
                        .spawn(move || {
                            let decoded = match &stream_source {
                                PackSoundSource::DiskPath(path) => load_ogg_file(path),
                                PackSoundSource::MemoryBytes(bytes) => decode_ogg_vorbis(bytes),
                            };
                            let mut mixer = mixer_ref
                                .lock()
                                .unwrap_or_else(|poisoned| poisoned.into_inner());
                            match decoded {
                                Ok(clip) => {
                                    mixer.attach_streaming_clip(voice_id, clip);
                                }
                                Err(_) => {
                                    mixer.fail_streaming_voice(voice_id);
                                }
                            }
                        });
                    if spawn_res.is_err() {
                        let mut mixer = self
                            .mixer
                            .lock()
                            .unwrap_or_else(|poisoned| poisoned.into_inner());
                        mixer.fail_streaming_voice(voice_id);
                        return None;
                    }
                    return Some(voice_id);
                }
            } else {
                let resolved_clip = self.load_or_cache_asset_clip(&sel.asset_key).or_else(|| {
                    if permit_fallback && self.fallback_enabled {
                        self.load_or_cache_fallback_clip(classify_fallback_patch(name))
                    } else {
                        eprintln!(
                            "[valkyria-audio] WARN: Unable to play missing sound asset '{}' for event '{name}'",
                            sel.asset_key
                        );
                        None
                    }
                })?;
                (lg, rg, resolved_pitch, bv, resolved_clip)
            }
        } else {
            if !permit_fallback || !self.fallback_enabled {
                eprintln!(
                    "[valkyria-audio] WARN: Unable to play unknown soundEvent: minecraft:{name}"
                );
                return None;
            }
            let fallback_clip =
                self.load_or_cache_fallback_clip(classify_fallback_patch(name))?;
            let bv = sanitize_unit_volume(volume);
            (
                spatial.left_gain,
                spatial.right_gain,
                spatial.pitch,
                bv,
                fallback_clip,
            )
        };

        let (event_tag, max_same_event) = sound_event_concurrency_policy(name);
        let voice = VoiceParams::new((*clip).clone(), left_gain, right_gain, final_pitch)
            .with_category(effective_category)
            .with_base_volume(base_volume)
            .with_position(pos)
            .with_rolloff(rolloff_distance(volume))
            .with_record_pos(record_pos);
        let mut mixer = self
            .mixer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        mixer.reap_finished();
        mixer.play_with_tag(voice, event_tag, max_same_event)
    }

    /// Plays a jukebox record event at block position `pos` (volume `4.0` -> 64-block rolloff,
    /// pitch `1.0`, category [`SoundCategory::Records`]), matching vanilla `RenderGlobal.playRecord`.
    ///
    /// Always stops any record previously playing at `pos`. Skips cleanly without emitting a
    /// fallback beep if the record's streaming `.ogg` asset is missing.
    pub fn play_record_at(&mut self, pos: [i32; 3], event_name: &str) -> Option<VoiceId> {
        self.stop_record_at(pos);
        if event_name.is_empty() {
            return None;
        }
        self.play_sound_event_internal(
            event_name,
            SoundCategory::Records,
            Some([f64::from(pos[0]), f64::from(pos[1]), f64::from(pos[2])]),
            4.0,
            1.0,
            Some(pos),
            false,
        )
    }

    /// Schedules a sound event to play after `delay_ticks` 20 TPS client ticks
    /// (`SoundManager.playDelayedSound`, used for vanilla distance-delayed thunder).
    ///
    /// When `delay_ticks == 0`, plays immediately.
    pub fn play_sound_delayed(
        &mut self,
        event: &str,
        category: SoundCategory,
        pos: Option<[f64; 3]>,
        volume: f32,
        pitch: f32,
        delay_ticks: u32,
    ) {
        if event.is_empty() {
            return;
        }
        if delay_ticks == 0 {
            self.play_sound_event(event, category, pos, volume, pitch);
            return;
        }
        let trigger_tick = self.play_time.saturating_add(u64::from(delay_ticks));
        self.delayed_sounds.push(DelayedSound {
            event: event.to_owned(),
            category,
            pos,
            volume,
            pitch,
            schedule: DelaySchedule::AtTick(trigger_tick),
        });
    }

    /// Schedules a sound event to play after `delay_secs` seconds (speed-of-sound `distanceDelay`,
    /// e.g. Firework blasts/twinkles scheduling `dist / 40.0` seconds per `WorldClient.java:318-327`).
    ///
    /// - When `!delay_secs.is_finite() || delay_secs <= 0.0`, plays immediately and returns its [`VoiceId`].
    /// - When `delay_secs > 0.0`, queues the cue to fire when ticked via [`Self::tick`] /
    ///   [`Self::tick_delayed_sounds`] (0.05 s per 20 TPS tick) or [`Self::update`] (`dt_secs`),
    ///   and returns `None`.
    pub fn play_sound_event_delayed(
        &mut self,
        name: &str,
        category: SoundCategory,
        pos: Option<[f64; 3]>,
        volume: f32,
        pitch: f32,
        delay_secs: f32,
    ) -> Option<VoiceId> {
        if name.is_empty() {
            return None;
        }
        if !delay_secs.is_finite() || delay_secs <= 0.0 {
            return self.play_sound_event(name, category, pos, volume, pitch);
        }
        self.delayed_sounds.push(DelayedSound {
            event: name.to_owned(),
            category,
            pos,
            volume,
            pitch,
            schedule: DelaySchedule::AfterSecs(delay_secs),
        });
        None
    }

    /// Computes vanilla 1.8.9 speed-of-sound delay in seconds (`WorldClient.java:319-324`):
    /// returns `dist / 40.0` when `dist_sq > 100.0` (`dist > 10` blocks), or `0.0` otherwise.
    #[inline]
    pub fn compute_distance_delay_secs(listener_pos: [f64; 3], sound_pos: [f64; 3]) -> f32 {
        let dx = sound_pos[0] - listener_pos[0];
        let dy = sound_pos[1] - listener_pos[1];
        let dz = sound_pos[2] - listener_pos[2];
        let dist_sq = dx * dx + dy * dy + dz * dz;
        if dist_sq.is_finite() && dist_sq > 100.0 {
            (dist_sq.sqrt() / 40.0) as f32
        } else {
            0.0
        }
    }

    /// Plays a positional sound matching `WorldClient.playSound(x, y, z, name, vol, pitch, distanceDelay)`
    /// (`WorldClient.java:318-327`): when `distance_delay` is `true` and `dist_sq > 100.0`, schedules
    /// the cue via [`Self::play_sound_event_delayed`] with `delay_secs = dist / 40.0`.
    pub fn play_sound_with_distance_delay(
        &mut self,
        name: &str,
        category: SoundCategory,
        pos: [f64; 3],
        volume: f32,
        pitch: f32,
        distance_delay: bool,
    ) -> Option<VoiceId> {
        let delay_secs = if distance_delay {
            Self::compute_distance_delay_secs(self.listener_pos, pos)
        } else {
            0.0
        };
        self.play_sound_event_delayed(name, category, Some(pos), volume, pitch, delay_secs)
    }

    /// Number of delayed sound cues currently waiting in the queue.
    #[inline]
    pub fn pending_delayed_sound_count(&self) -> usize {
        self.delayed_sounds.len()
    }

    /// Advances the engine by one 20 TPS client tick (`0.05` seconds), firing any ready delayed cues.
    #[inline]
    pub fn tick(&mut self) {
        self.tick_delayed_sounds();
    }

    /// Advances pending delayed sound cues by `dt_secs` seconds (continuous frame-time update),
    /// firing any cues whose delay has elapsed.
    pub fn update(&mut self, dt_secs: f32) {
        if !dt_secs.is_finite() || dt_secs <= 0.0 {
            return;
        }
        self.tick_accum_secs += dt_secs;
        let whole_ticks = (self.tick_accum_secs / 0.05).floor() as u64;
        if whole_ticks > 0 {
            self.play_time = self.play_time.saturating_add(whole_ticks);
            self.tick_accum_secs -= (whole_ticks as f32) * 0.05;
        }
        if self.delayed_sounds.is_empty() {
            return;
        }
        self.advance_and_fire_delayed(dt_secs);
    }

    /// Advances the delayed sound clock by one 20 TPS tick (`SoundManager.updateAllSounds`)
    /// and plays any queued delayed sounds whose trigger tick or delay duration has been reached.
    pub fn tick_delayed_sounds(&mut self) {
        self.play_time = self.play_time.saturating_add(1);
        if self.delayed_sounds.is_empty() {
            return;
        }
        self.advance_and_fire_delayed(0.05);
    }

    fn advance_and_fire_delayed(&mut self, dt_secs: f32) {
        let now = self.play_time;
        let mut ready = Vec::new();
        let mut pending = Vec::with_capacity(self.delayed_sounds.len());

        for mut sound in self.delayed_sounds.drain(..) {
            let is_ready = match &mut sound.schedule {
                DelaySchedule::AtTick(trigger_tick) => *trigger_tick <= now,
                DelaySchedule::AfterSecs(remaining) => {
                    *remaining -= dt_secs;
                    *remaining <= 1e-5
                }
            };
            if is_ready {
                ready.push(sound);
            } else {
                pending.push(sound);
            }
        }
        self.delayed_sounds = pending;
        for sound in ready {
            self.play_sound_event(
                &sound.event,
                sound.category,
                sound.pos,
                sound.volume,
                sound.pitch,
            );
        }
    }

    /// Starts or updates a moving/looping entity sound keyed by `(entity_id, channel_slot)`
    /// (matching vanilla `MovingSoundMinecart`, `MovingSoundMinecartRiding`, and `GuardianSound`).
    ///
    /// While active, updates live 3D position, volume, stereo gains, and pitch without restarting
    /// the looping clip. Setting `volume <= 0.0` on an already-active loop sound silences it in
    /// place without killing the voice so it resumes smoothly when volume rises again.
    pub fn update_entity_loop_sound(
        &mut self,
        key: (i32, u8),
        event: &str,
        category: SoundCategory,
        pos: Option<[f64; 3]>,
        volume: f32,
        pitch: f32,
    ) {
        if event.is_empty() {
            self.stop_entity_loop_sound(key);
            return;
        }

        let listener_right =
            ListenerPose::new([0.0, 0.0, 0.0], self.listener_yaw_deg, self.listener_pitch_deg)
                .right_vec();
        let rel_pos = pos.map(|p| {
            [
                (p[0] - self.listener_pos[0]) as f32,
                (p[1] - self.listener_pos[1]) as f32,
                (p[2] - self.listener_pos[2]) as f32,
            ]
        });
        let rolloff = rolloff_distance(volume);

        let existing_info = self.entity_loop_sounds.get(&key).map(|e| {
            (
                e.voice_id,
                e.event == event,
                e.category,
                e.entry_volume,
                e.entry_pitch,
            )
        });
        if let Some((voice_id, same_event, existing_cat, existing_vol, existing_pitch)) =
            existing_info
        {
            if same_event {
                let effective_gain = normalized_volume(
                    volume,
                    existing_vol,
                    existing_cat,
                    self.volumes.as_array(),
                );
                let (lg, rg) =
                    compute_relative_stereo_gain(listener_right, rel_pos, rolloff, effective_gain);
                let base_volume = sanitize_unit_volume(volume * existing_vol);
                let resolved_pitch = normalized_pitch(pitch, existing_pitch);
                let updated = {
                    let mut mixer = self
                        .mixer
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                    mixer.update_voice_state(
                        voice_id,
                        pos,
                        base_volume,
                        rolloff,
                        lg,
                        rg,
                        resolved_pitch,
                    )
                };
                if updated {
                    return;
                }
                self.entity_loop_sounds.remove(&key);
            } else {
                self.stop_entity_loop_sound(key);
            }
        }

        let rng = self.next_rng_u32();
        let selected = self.registry.select_sound(event, rng);
        let effective_category = selected.as_ref().map_or(category, |sel| sel.category);
        let entry_volume = selected.as_ref().map_or(1.0, |sel| sel.volume);
        let entry_pitch = selected.as_ref().map_or(1.0, |sel| sel.pitch);

        let pre_atten_vol = normalized_volume(
            volume,
            entry_volume,
            effective_category,
            self.volumes.as_array(),
        );
        if pre_atten_vol <= 0.0 {
            return;
        }

        let clip = if let Some(sel) = selected {
            match self.load_or_cache_asset_clip(&sel.asset_key).or_else(|| {
                if self.fallback_enabled {
                    self.load_or_cache_fallback_clip(classify_fallback_patch(event))
                } else {
                    eprintln!(
                        "[valkyria-audio] WARN: Unable to play missing sound asset '{}' for looping event '{event}'",
                        sel.asset_key
                    );
                    None
                }
            }) {
                Some(c) => c,
                None => return,
            }
        } else if self.fallback_enabled {
            match self.load_or_cache_fallback_clip(classify_fallback_patch(event)) {
                Some(c) => c,
                None => return,
            }
        } else {
            eprintln!(
                "[valkyria-audio] WARN: Unable to play unknown looping soundEvent: minecraft:{event}"
            );
            return;
        };

        let (lg, rg) =
            compute_relative_stereo_gain(listener_right, rel_pos, rolloff, pre_atten_vol);
        let base_volume = sanitize_unit_volume(volume * entry_volume);
        let resolved_pitch = normalized_pitch(pitch, entry_pitch);
        let voice = VoiceParams::new((*clip).clone(), lg, rg, resolved_pitch)
            .with_looping(true)
            .with_category(effective_category)
            .with_base_volume(base_volume)
            .with_position(pos)
            .with_rolloff(rolloff);

        let voice_id = {
            let mut mixer = self
                .mixer
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            mixer.reap_finished();
            mixer.play(voice)
        };

        if let Some(voice_id) = voice_id {
            self.entity_loop_sounds.insert(
                key,
                EntityLoopSound {
                    voice_id,
                    event: event.to_owned(),
                    category: effective_category,
                    entry_volume,
                    entry_pitch,
                },
            );
        }
    }

    /// Stops and removes the moving/looping entity sound registered under `key`, if any.
    pub fn stop_entity_loop_sound(&mut self, key: (i32, u8)) {
        if let Some(entry) = self.entity_loop_sounds.remove(&key) {
            let mut mixer = self
                .mixer
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            mixer.stop(entry.voice_id);
            mixer.reap_finished();
        }
    }

    /// Retains only moving/looping entity sounds for which `keep(&key)` returns `true`,
    /// immediately stopping all other entity loop voices in the mixer.
    pub fn retain_entity_loop_sounds<F: FnMut(&(i32, u8)) -> bool>(&mut self, mut keep: F) {
        let mut to_stop = Vec::new();
        self.entity_loop_sounds.retain(|key, entry| {
            if keep(key) {
                true
            } else {
                to_stop.push(entry.voice_id);
                false
            }
        });
        if !to_stop.is_empty() {
            let mut mixer = self
                .mixer
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            for voice_id in to_stop {
                mixer.stop(voice_id);
            }
            mixer.reap_finished();
        }
    }

    /// Stops any jukebox record currently playing at block position `pos`.
    ///
    /// Returns `true` if an active record voice at `pos` was stopped.
    pub fn stop_record_at(&mut self, pos: [i32; 3]) -> bool {
        let mut mixer = self
            .mixer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let stopped = mixer.stop_record_at(pos);
        mixer.reap_finished();
        stopped
    }

    /// Returns `true` if a jukebox record is currently playing at block position `pos`.
    pub fn is_record_playing_at(&self, pos: [i32; 3]) -> bool {
        let mixer = self
            .mixer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        mixer.is_record_playing_at(pos)
    }

    /// Plays the vanilla UI button click (`"gui.button.press"`, non-positional `Master`,
    /// volume `0.25` per `PositionedSoundRecord.java:6-8`).
    pub fn play_ui_click(&mut self) -> Option<VoiceId> {
        self.play_sound_event("gui.button.press", SoundCategory::Master, None, 0.25, 1.0)
    }

    /// Plays the vanilla block break sound for `block_id` (`0..=197`) at world position `pos`.
    pub fn play_block_break(&mut self, block_id: u16, pos: [f64; 3]) -> Option<VoiceId> {
        if block_id == 0 {
            return None;
        }
        let group = block_sound_group(block_id);
        self.play_sound_event(
            group.break_sound(),
            SoundCategory::Blocks,
            Some(pos),
            group.break_volume(),
            group.break_pitch(),
        )
    }

    /// Plays the vanilla block placement sound for `block_id` (`0..=197`) at world position `pos`.
    pub fn play_block_place(&mut self, block_id: u16, pos: [f64; 3]) -> Option<VoiceId> {
        if block_id == 0 {
            return None;
        }
        let group = block_sound_group(block_id);
        self.play_sound_event(
            group.place_sound(),
            SoundCategory::Blocks,
            Some(pos),
            group.place_volume(),
            group.place_pitch(),
        )
    }

    /// Plays the vanilla mining/block-hit sound (`PlayerControllerMP.onPlayerDamageBlock`):
    /// `step_sound`, `SoundCategory::Blocks`, `volume = (group.volume() + 1.0) / 8.0`,
    /// `pitch = group.pitch() * 0.5`.
    pub fn play_block_hit(&mut self, block_id: u16, pos: [f64; 3]) -> Option<VoiceId> {
        if block_id == 0 {
            return None;
        }
        let group = block_sound_group(block_id);
        let step_sound = group.step_sound();
        if step_sound.is_empty() {
            return None;
        }
        self.play_sound_event(
            step_sound,
            SoundCategory::Blocks,
            Some(pos),
            (group.volume() + 1.0) / 8.0,
            group.pitch() * 0.5,
        )
    }

    /// Plays the vanilla footstep sound for `block_id` (`0..=197`) at world position `pos`.
    pub fn play_footstep(&mut self, block_id: u16, pos: [f64; 3]) -> Option<VoiceId> {
        if block_id == 0 {
            return None;
        }
        let group = block_sound_group(block_id);
        let step_sound = group.step_sound();
        if step_sound.is_empty() {
            return None;
        }
        self.play_sound_event(
            step_sound,
            SoundCategory::Players,
            Some(pos),
            group.step_volume(),
            group.step_pitch(),
        )
    }

    /// Plays the exact vanilla 1.8.9 `EntityLivingBase.fall` landing block step sound
    /// (`EntityLivingBase.java:827-828`: `vol = soundType.volume * 0.5`, `pitch = frequency * 0.75`).
    pub fn play_fall_step(&mut self, block_id: u16, pos: [f64; 3]) -> Option<VoiceId> {
        if block_id == 0 {
            return None;
        }
        let group = block_sound_group(block_id);
        let step_sound = group.step_sound();
        if step_sound.is_empty() {
            return None;
        }
        self.play_sound_event(
            step_sound,
            SoundCategory::Players,
            Some(pos),
            group.volume() * 0.5,
            group.pitch() * 0.75,
        )
    }

    /// Plays a player hurt/damage impact sound (optionally positioned in 3D space).
    pub fn play_hurt(&mut self, pos: Option<[f64; 3]>) -> Option<VoiceId> {
        let jitter = self.next_pitch_jitter(0.15);
        self.play_sound_event(
            "game.player.hurt",
            SoundCategory::Players,
            pos,
            1.0,
            1.0 + jitter,
        )
    }

    /// Silent no-op: vanilla Minecraft 1.8.9 has no `"game.player.swing"` sound event
    /// (sword sweep audio was introduced in 1.9). Kept for API compatibility.
    pub fn play_swing(&mut self) -> Option<VoiceId> {
        None
    }

    // ------------------------------------------------------------------------
    // Headless Mixer Pump & Voice Control
    // ------------------------------------------------------------------------

    /// Headless real-time stereo PCM mixer pump (`[L0, R0, L1, R1, ...]`).
    ///
    /// Always compiled regardless of the `live-output` feature; safe for unit tests, offline
    /// rendering, or custom audio backends.
    pub fn mix_frame(&mut self, output: &mut [f32]) {
        let mut mixer = self
            .mixer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        mixer.mix(output);
    }

    /// Number of currently playing voices in the mixer.
    pub fn active_voice_count(&self) -> usize {
        let mixer = self
            .mixer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        mixer.active_voice_count()
    }

    /// Returns `true` if `id` is currently playing in the mixer.
    pub fn is_voice_playing(&self, id: VoiceId) -> bool {
        let mixer = self
            .mixer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        mixer.is_playing(id)
    }

    /// Stops a single active voice by [`VoiceId`].
    pub fn stop_voice(&mut self, id: VoiceId) -> bool {
        let mut mixer = self
            .mixer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        mixer.stop(id)
    }

    /// Stops all currently playing voices, clears queued delayed sounds, and clears active
    /// moving/looping entity sounds.
    pub fn stop_all(&mut self) {
        self.delayed_sounds.clear();
        self.tick_accum_secs = 0.0;
        self.entity_loop_sounds.clear();
        let mut mixer = self
            .mixer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        mixer.stop_all();
    }

    /// Pauses all gameplay voices (`SoundManager.pauseAllSounds`), keeping UI clicks audible.
    pub fn pause_all(&mut self) {
        let mut mixer = self
            .mixer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        mixer.set_paused(true);
    }

    /// Resumes paused gameplay voices (`SoundManager.resumeAllSounds`).
    pub fn resume_all(&mut self) {
        let mut mixer = self
            .mixer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        mixer.set_paused(false);
    }

    /// Stops any jukebox records inside chunk `(chunk_x, chunk_z)` on chunk unload.
    pub fn stop_records_in_chunk(&mut self, chunk_x: i32, chunk_z: i32) -> bool {
        let mut mixer = self
            .mixer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        mixer.stop_records_in_chunk(chunk_x, chunk_z)
    }

    /// Releases `Arc` clip references held by finished mixer slots.
    pub fn reap_finished(&mut self) -> usize {
        let mut mixer = self
            .mixer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        mixer.reap_finished()
    }

    // ------------------------------------------------------------------------
    // Clip LRU Cache Controls
    // ------------------------------------------------------------------------

    /// Inserts a pre-decoded [`PcmClip`] directly into the LRU cache under `asset_key`.
    pub fn precache_clip(&mut self, asset_key: impl Into<String>, clip: Arc<PcmClip>) {
        self.clip_cache.insert(asset_key.into(), clip);
    }

    /// Number of clips currently resident in the LRU cache.
    #[inline]
    pub fn cache_len(&self) -> usize {
        self.clip_cache.len()
    }

    /// Maximum capacity of the clip LRU cache.
    #[inline]
    pub const fn cache_capacity(&self) -> usize {
        self.clip_cache.capacity()
    }

    /// Updates the LRU cache capacity, evicting least-recently-used clips if necessary.
    #[inline]
    pub fn set_cache_capacity(&mut self, capacity: usize) {
        self.clip_cache.set_capacity(capacity);
    }

    /// Total clip LRU cache hits.
    #[inline]
    pub const fn cache_hits(&self) -> u64 {
        self.clip_cache.hits()
    }

    /// Total clip LRU cache misses.
    #[inline]
    pub const fn cache_misses(&self) -> u64 {
        self.clip_cache.misses()
    }

    /// Total clip LRU cache evictions.
    #[inline]
    pub const fn cache_evictions(&self) -> u64 {
        self.clip_cache.evictions()
    }

    /// Clears all cached clips.
    #[inline]
    pub fn clear_cache(&mut self) {
        self.clip_cache.clear();
    }

    // ------------------------------------------------------------------------
    // Optional Real-Time `cpal` Hardware Output Thread
    // ------------------------------------------------------------------------

    /// Starts the dedicated real-time `cpal` hardware playback thread pulling from this engine's
    /// shared [`SoundMixer`].
    ///
    /// If already running, returns the active stream's [`LiveOutputInfo`] without spawning a
    /// duplicate stream. Gracefully returns `Err(AudioError::Output(_))` on headless hosts.
    #[cfg(feature = "live-output")]
    pub fn start_live_output(&mut self) -> Result<LiveOutputInfo, AudioError> {
        if let Some(ref thread) = self.live_thread {
            return Ok(thread.info());
        }
        let thread = LiveAudioThread::spawn(Arc::clone(&self.mixer))?;
        let info = thread.info();
        self.live_thread = Some(thread);
        Ok(info)
    }

    /// Stops and joins the live hardware audio output thread if running.
    #[cfg(feature = "live-output")]
    pub fn stop_live_output(&mut self) {
        if let Some(mut thread) = self.live_thread.take() {
            thread.stop();
        }
    }

    /// Returns `true` if the real-time `cpal` output thread is currently active.
    #[cfg(feature = "live-output")]
    #[inline]
    pub fn is_live_output_active(&self) -> bool {
        self.live_thread.is_some()
    }

    /// Returns the active hardware stream parameters if live output is running.
    #[cfg(feature = "live-output")]
    #[inline]
    pub fn live_output_info(&self) -> Option<LiveOutputInfo> {
        self.live_thread.as_ref().map(LiveAudioThread::info)
    }

    // ------------------------------------------------------------------------
    // Internal Helpers
    // ------------------------------------------------------------------------

    fn load_or_cache_asset_clip(&mut self, asset_key: &str) -> Option<Arc<PcmClip>> {
        if let Some(clip) = self.clip_cache.get(asset_key) {
            return Some(clip);
        }

        if let Some(pack_src) = self.pack_ogg_overrides.get(asset_key) {
            let decoded = match pack_src {
                PackSoundSource::DiskPath(path) => load_ogg_file(path).ok()?,
                PackSoundSource::MemoryBytes(bytes) => decode_ogg_vorbis(bytes).ok()?,
            };
            let arc = Arc::new(decoded);
            self.clip_cache
                .insert(asset_key.to_owned(), Arc::clone(&arc));
            return Some(arc);
        }

        let assets_dir = self.assets_dir.as_ref()?;
        let path = self.asset_index.resolve_object_path(assets_dir, asset_key)?;
        let decoded = load_ogg_file(&path).ok()?;
        let arc = Arc::new(decoded);
        self.clip_cache.insert(asset_key.to_owned(), Arc::clone(&arc));
        Some(arc)
    }

    fn load_or_cache_fallback_clip(&mut self, patch: FallbackPatch) -> Option<Arc<PcmClip>> {
        if !self.fallback_enabled {
            return None;
        }
        let key = patch.cache_key();
        if let Some(clip) = self.clip_cache.get(&key) {
            return Some(clip);
        }
        let synth = Arc::new(synthesize_fallback_clip(patch, SYNTH_SAMPLE_RATE));
        self.clip_cache.insert(key, Arc::clone(&synth));
        Some(synth)
    }

    fn next_rng_u32(&mut self) -> u32 {
        self.rng_state = self.rng_state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.rng_state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 32) as u32
    }

    fn next_pitch_jitter(&mut self, max_delta: f32) -> f32 {
        let u = (self.next_rng_u32() as f32) / (u32::MAX as f32);
        (u * 2.0 - 1.0) * max_delta
    }
}

#[inline]
fn is_streaming_music_or_record_event(name: &str) -> bool {
    let stripped = name.strip_prefix("minecraft:").unwrap_or(name);
    stripped.starts_with("music.") || stripped.starts_with("records.")
}

/// Returns `(event_tag, max_same_event)` for zero-allocation anti-spam in [`SoundMixer`].
///
/// - UI clicks, music, records, note blocks, and thunder return `(0, 0)` (unrestricted).
/// - Continuous environmental loops (`rain`, `cave`, `water`, `lava`, `fire`, `portal`) are
///   capped at `4` concurrent voices to prevent noise-wall clipping.
/// - All other gameplay/mob events are capped at `8` concurrent voices and collapse same-tick
///   phase-aligned duplicates at the same spot.
#[inline]
fn sound_event_concurrency_policy(name: &str) -> (u64, usize) {
    let stripped = name.strip_prefix("minecraft:").unwrap_or(name);
    if matches!(
        stripped,
        "gui.button.press" | "random.click" | "random.wood_click" | "ambient.weather.thunder"
    ) || stripped.starts_with("music.")
        || stripped.starts_with("records.")
        || stripped.starts_with("note.")
    {
        return (0, 0);
    }

    let tag = fnv1a_64(stripped.as_bytes()).max(1);
    let cap = match stripped {
        "ambient.weather.rain"
        | "ambient.cave.cave"
        | "liquid.water"
        | "liquid.lava"
        | "fire.fire"
        | "portal.portal" => 4,
        _ => 8,
    };
    (tag, cap)
}

#[inline]
fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash = 0xCBF2_9CE4_8422_2325u64;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
    hash
}

// ============================================================================
// Vanilla 1.8.9 Ambient Music Ticker (`MusicTicker.java`)
// ============================================================================

/// Vanilla Minecraft 1.8.9 `MusicTicker.MusicType` definitions with exact event names
/// and inter-track tick delays (at 20 TPS).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MusicType {
    /// Main menu music (`"music.menu"`, delay `20..=600` ticks).
    Menu,
    /// Overworld survival gameplay music (`"music.game"`, delay `12000..=24000` ticks).
    Game,
    /// Creative mode gameplay music (`"music.game.creative"`, delay `1200..=3600` ticks).
    Creative,
    /// End credits music (`"music.game.end.credits"`, delay `i32::MAX..=i32::MAX`).
    Credits,
    /// Nether dimension music (`"music.game.nether"`, delay `1200..=3600` ticks).
    Nether,
    /// Ender Dragon boss fight music (`"music.game.end.dragon"`, delay `0..=0` ticks).
    EndBoss,
    /// The End dimension music (`"music.game.end"`, delay `6000..=24000` ticks).
    End,
}

impl MusicType {
    /// Vanilla 1.8.9 sound event name (`ResourceLocation` path) for this music pool.
    #[inline]
    pub const fn event_name(self) -> &'static str {
        match self {
            Self::Menu => "music.menu",
            Self::Game => "music.game",
            Self::Creative => "music.game.creative",
            Self::Credits => "music.game.end.credits",
            Self::Nether => "music.game.nether",
            Self::EndBoss => "music.game.end.dragon",
            Self::End => "music.game.end",
        }
    }

    /// Minimum delay in 20 TPS ticks before scheduling the next track (`MusicTicker.MusicType.minDelay`).
    #[inline]
    pub const fn min_delay(self) -> i32 {
        match self {
            Self::Menu => 20,
            Self::Game => 12_000,
            Self::Creative => 1_200,
            Self::Credits => i32::MAX,
            Self::Nether => 1_200,
            Self::EndBoss => 0,
            Self::End => 6_000,
        }
    }

    /// Maximum delay in 20 TPS ticks before scheduling the next track (`MusicTicker.MusicType.maxDelay`).
    #[inline]
    pub const fn max_delay(self) -> i32 {
        match self {
            Self::Menu => 600,
            Self::Game => 24_000,
            Self::Creative => 3_600,
            Self::Credits => i32::MAX,
            Self::Nether => 3_600,
            Self::EndBoss => 0,
            Self::End => 24_000,
        }
    }
}

/// Vanilla Minecraft 1.8.9 ambient music scheduler (`MusicTicker.java:9-84`).
///
/// Tick at 20 TPS via [`MusicTicker::tick`]. Stops the currently playing track immediately when
/// the active [`MusicType`] changes, and skips cleanly without emitting a synthetic fallback
/// beep if the streaming `.ogg` asset is missing.
#[derive(Debug, Clone)]
pub struct MusicTicker {
    current_music: Option<(MusicType, VoiceId)>,
    time_until_next_music: i32,
    rng_state: u64,
}

impl Default for MusicTicker {
    fn default() -> Self {
        Self::new()
    }
}

impl MusicTicker {
    /// Creates a new [`MusicTicker`] with vanilla's initial 100-tick (5-second) delay.
    #[inline]
    pub const fn new() -> Self {
        Self::with_seed(DEFAULT_RNG_SEED)
    }

    /// Creates a new [`MusicTicker`] with an explicit deterministic PRNG seed.
    #[inline]
    pub const fn with_seed(seed: u64) -> Self {
        Self {
            current_music: None,
            time_until_next_music: 100,
            rng_state: if seed == 0 { DEFAULT_RNG_SEED } else { seed },
        }
    }

    /// Advances the music scheduler by one 20 TPS client tick (`MusicTicker.update`).
    pub fn tick(&mut self, engine: &mut LiveSoundEngine, music_type: MusicType) {
        if let Some((playing_type, voice_id)) = self.current_music {
            if playing_type != music_type {
                engine.stop_voice(voice_id);
                self.time_until_next_music = self.random_range(0, music_type.min_delay() / 2);
            }

            if !engine.is_voice_playing(voice_id) {
                self.current_music = None;
                let next_delay = self.random_range(music_type.min_delay(), music_type.max_delay());
                self.time_until_next_music = next_delay.min(self.time_until_next_music);
            }
        }

        if self.current_music.is_none() {
            // Clamp countdown to the active music pool's max_delay so switching from a long-delay
            // pool (e.g. Overworld Game: up to 24,000 ticks / 20 min) into Nether/Creative/Menu/EndBoss
            // never stalls waiting for the old timer!
            self.time_until_next_music = self.time_until_next_music.min(music_type.max_delay());
            let prev = self.time_until_next_music;
            self.time_until_next_music = self.time_until_next_music.saturating_sub(1);
            if prev <= 0 {
                self.play_music(engine, music_type);
            }
        }
    }

    /// Starts playing a track for `music_type` immediately (`MusicTicker.func_181558_a`).
    ///
    /// If the streaming `.ogg` asset is missing or music volume is `0.0`, skips cleanly
    /// without playing a fallback beep and reschedules into `min_delay..=max_delay`.
    pub fn play_music(&mut self, engine: &mut LiveSoundEngine, music_type: MusicType) {
        if let Some((_, prev_id)) = self.current_music.take() {
            engine.stop_voice(prev_id);
        }

        if let Some(voice_id) = engine.play_sound_event_internal(
            music_type.event_name(),
            SoundCategory::Music,
            None,
            1.0,
            1.0,
            None,
            false,
        ) {
            self.current_music = Some((music_type, voice_id));
            self.time_until_next_music = i32::MAX;
        } else {
            self.current_music = None;
            self.time_until_next_music =
                self.random_range(music_type.min_delay(), music_type.max_delay());
        }
    }

    /// Stops any currently playing music track and resets the timer to `0` (`MusicTicker.func_181557_a`).
    pub fn stop_music(&mut self, engine: &mut LiveSoundEngine) {
        if let Some((_, voice_id)) = self.current_music.take() {
            engine.stop_voice(voice_id);
            self.time_until_next_music = 0;
        }
    }

    /// Returns the currently playing `(MusicType, VoiceId)` if music is active.
    #[inline]
    pub const fn current_music(&self) -> Option<(MusicType, VoiceId)> {
        self.current_music
    }

    /// Remaining 20 TPS ticks until the next music track will be scheduled.
    #[inline]
    pub const fn time_until_next_music(&self) -> i32 {
        self.time_until_next_music
    }

    /// Overrides the remaining 20 TPS ticks until the next music track.
    #[inline]
    pub fn set_time_until_next_music(&mut self, ticks: i32) {
        self.time_until_next_music = ticks;
    }

    fn random_range(&mut self, min: i32, max: i32) -> i32 {
        if min >= max {
            return min;
        }
        let span = (i64::from(max) - i64::from(min) + 1) as u64;
        let r = self.next_rng_u64() % span;
        (i64::from(min) + r as i64) as i32
    }

    fn next_rng_u64(&mut self) -> u64 {
        self.rng_state = self.rng_state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.rng_state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}
