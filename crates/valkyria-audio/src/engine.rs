//! High-level Minecraft 1.8.9 sound engine combining asset lookup, OGG decoding/caching,
//! 3D spatialization, software PCM mixing, and optional live `cpal` hardware playback.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::decode::load_ogg_file;
use crate::index::{AssetIndex, AudioError, SoundRegistry};
use crate::mixer::{PcmClip, SoundMixer, VoiceId, VoiceParams};
use crate::spatial::{
    ListenerPose, SoundCategory, SoundRequest, compute_stereo_gain, normalized_pitch,
    normalized_volume, rolloff_distance,
};

/// Default PRNG seed used for weighted `sounds.json` variant selection.
const DEFAULT_RNG_SEED: u64 = 0x9E37_79B9_7F4A_7C15;

/// Complete Minecraft 1.8.9 audio engine combining [`AssetIndex`], [`SoundRegistry`],
/// a decoded [`PcmClip`] cache, and a real-time [`SoundMixer`].
#[derive(Debug)]
pub struct SoundEngine {
    assets_dir: PathBuf,
    asset_index: AssetIndex,
    registry: SoundRegistry,
    clip_cache: HashMap<String, Arc<PcmClip>>,
    mixer: Arc<Mutex<SoundMixer>>,
    rng_state: u64,
}

impl SoundEngine {
    /// Creates a new [`SoundEngine`] with a fresh [`SoundMixer`] running at `output_sample_rate`.
    pub fn new(
        assets_dir: impl Into<PathBuf>,
        asset_index: AssetIndex,
        registry: SoundRegistry,
        output_sample_rate: u32,
    ) -> Self {
        Self::with_mixer(
            assets_dir,
            asset_index,
            registry,
            Arc::new(Mutex::new(SoundMixer::new(output_sample_rate))),
        )
    }

    /// Creates a new [`SoundEngine`] backed by an existing shared `Arc<Mutex<SoundMixer>>`.
    pub fn with_mixer(
        assets_dir: impl Into<PathBuf>,
        asset_index: AssetIndex,
        registry: SoundRegistry,
        mixer: Arc<Mutex<SoundMixer>>,
    ) -> Self {
        Self {
            assets_dir: assets_dir.into(),
            asset_index,
            registry,
            clip_cache: HashMap::new(),
            mixer,
            rng_state: DEFAULT_RNG_SEED,
        }
    }

    /// Loads `<assets_dir>/indexes/<index_name>.json` and `minecraft/sounds.json` from disk
    /// to initialize a ready-to-use [`SoundEngine`].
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
        let mut registry = SoundRegistry::from_json(&sounds_json)?;
        registry.prune_missing_entries(|key| {
            asset_index
                .resolve_object_path(assets_dir, key)
                .is_some_and(|p| p.is_file())
        });

        Ok(Self::new(
            assets_dir.to_path_buf(),
            asset_index,
            registry,
            output_sample_rate,
        ))
    }

    /// Root `assets` directory used to resolve hashed `objects/<hh>/<hash>` audio files.
    #[inline]
    pub fn assets_dir(&self) -> &Path {
        &self.assets_dir
    }

    /// Returns a reference to the loaded [`AssetIndex`].
    #[inline]
    pub fn asset_index(&self) -> &AssetIndex {
        &self.asset_index
    }

    /// Returns a reference to the [`SoundRegistry`].
    #[inline]
    pub fn registry(&self) -> &SoundRegistry {
        &self.registry
    }

    /// Returns a mutable reference to the [`SoundRegistry`] (e.g. to overlay resource packs).
    #[inline]
    pub fn registry_mut(&mut self) -> &mut SoundRegistry {
        &mut self.registry
    }

    /// Returns a cloned handle to the underlying shared [`SoundMixer`].
    #[inline]
    pub fn mixer(&self) -> Arc<Mutex<SoundMixer>> {
        Arc::clone(&self.mixer)
    }

    /// Sets the deterministic PRNG seed used for weighted variant selection.
    #[inline]
    pub fn set_rng_seed(&mut self, seed: u64) {
        self.rng_state = if seed == 0 { DEFAULT_RNG_SEED } else { seed };
    }

    /// Inserts a pre-decoded [`PcmClip`] into the engine's clip cache under `asset_key`.
    pub fn cache_clip(&mut self, asset_key: impl Into<String>, clip: Arc<PcmClip>) {
        self.clip_cache.insert(asset_key.into(), clip);
    }

    /// Returns a cached [`PcmClip`] if already decoded.
    #[inline]
    pub fn cached_clip(&self, asset_key: &str) -> Option<&Arc<PcmClip>> {
        self.clip_cache.get(asset_key)
    }

    /// Number of decoded clips currently retained in the cache.
    #[inline]
    pub fn cached_clip_count(&self) -> usize {
        self.clip_cache.len()
    }

    /// Clears all cached decoded clips.
    pub fn clear_cache(&mut self) {
        self.clip_cache.clear();
    }

    /// Loads and caches the OGG Vorbis clip for `asset_key` (e.g. `"minecraft/sounds/dig/stone1.ogg"`).
    ///
    /// Returns the cached `Arc<PcmClip>` immediately if already loaded; otherwise resolves
    /// `<assets_dir>/objects/<hash[0..2]>/<hash>` via [`AssetIndex`], decodes via `symphonia`,
    /// stores it in the cache, and returns it.
    pub fn load_clip(&mut self, asset_key: &str) -> Result<Arc<PcmClip>, AudioError> {
        if let Some(clip) = self.clip_cache.get(asset_key) {
            return Ok(Arc::clone(clip));
        }

        let path = self
            .asset_index
            .resolve_object_path(&self.assets_dir, asset_key)
            .ok_or_else(|| AudioError::MissingAsset {
                key: asset_key.to_owned(),
            })?;

        let decoded = Arc::new(load_ogg_file(&path)?);
        self.clip_cache
            .insert(asset_key.to_owned(), Arc::clone(&decoded));
        Ok(decoded)
    }

    /// Resolves a Minecraft sound event via [`SoundRegistry`], computes 3D stereo gain via
    /// [`compute_stereo_gain`], loads & caches the `.ogg` asset from `assets/objects/`, and
    /// pushes a playing voice into the [`SoundMixer`].
    ///
    /// Returns `Ok(None)` when the event is unknown, has zero weight, is completely attenuated
    /// (e.g. muted category or beyond rolloff distance), or the mixer's voice pool is full.
    /// Returns `Err(AudioError)` if the resolved asset is missing or fails OGG Vorbis decoding.
    pub fn play_event(
        &mut self,
        listener: &ListenerPose,
        req: &SoundRequest,
        category_volumes: &[f32; SoundCategory::COUNT],
    ) -> Result<Option<VoiceId>, AudioError> {
        let rng = self.next_rng_u32();
        let Some(selected) = self.registry.select_sound(&req.event, rng) else {
            return Ok(None);
        };

        // Resolve effective category from sounds.json (matching vanilla SoundManager.playSound).
        let effective_category = selected.category;
        let effective_req = SoundRequest {
            event: String::new(),
            pos: req.pos,
            volume: req.volume,
            pitch: req.pitch,
            category: effective_category,
        };

        let (mut left_gain, mut right_gain) =
            compute_stereo_gain(listener, &effective_req, category_volumes);
        if (selected.volume - 1.0).abs() > f32::EPSILON {
            let base = normalized_volume(req.volume, 1.0, effective_category, category_volumes);
            if base > 0.0 {
                let scaled = normalized_volume(
                    req.volume,
                    selected.volume,
                    effective_category,
                    category_volumes,
                );
                let ratio = scaled / base;
                left_gain *= ratio;
                right_gain *= ratio;
            }
        }

        if left_gain <= 0.0 && right_gain <= 0.0 {
            return Ok(None);
        }

        let clip = self.load_clip(&selected.asset_key)?;
        let pitch = normalized_pitch(req.pitch, selected.pitch);
        let base_volume = (req.volume * selected.volume).clamp(0.0, 1.0);
        let rolloff = rolloff_distance(req.volume);
        let world_pos = req
            .pos
            .map(|p| [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])]);
        let voice = VoiceParams::new((*clip).clone(), left_gain, right_gain, pitch)
            .with_category(effective_category)
            .with_base_volume(base_volume)
            .with_position(world_pos)
            .with_rolloff(rolloff);

        let mut mixer = self
            .mixer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        mixer.reap_finished();
        Ok(mixer.play(voice))
    }

    /// Mixes all active voices into an interleaved stereo `output` buffer (`[L0, R0, L1, R1, ...]`).
    pub fn mix(&mut self, output: &mut [f32]) {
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

    /// Stops a single active voice by [`VoiceId`].
    pub fn stop(&mut self, id: VoiceId) -> bool {
        let mut mixer = self
            .mixer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        mixer.stop(id)
    }

    /// Stops all active voices.
    pub fn stop_all(&mut self) {
        let mut mixer = self
            .mixer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        mixer.stop_all();
    }

    /// Releases clip references held by finished mixer slots.
    pub fn reap_finished(&mut self) -> usize {
        let mut mixer = self
            .mixer
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        mixer.reap_finished()
    }

    /// Starts a live hardware audio output stream pulling from this engine's [`SoundMixer`].
    #[cfg(feature = "live-output")]
    pub fn start_live_output(&self) -> Result<LiveAudioOutput, AudioError> {
        LiveAudioOutput::start(self.mixer())
    }

    fn next_rng_u32(&mut self) -> u32 {
        // SplitMix64 step for fast, deterministic variant selection.
        self.rng_state = self.rng_state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.rng_state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 32) as u32
    }
}

/// Non-blocking live `cpal` stereo output stream pulling mixed PCM frames from a shared
/// [`SoundMixer`].
///
/// Dropping this handle cleanly stops and releases the underlying audio stream.
#[cfg(feature = "live-output")]
pub struct LiveAudioOutput {
    _stream: cpal::Stream,
    sample_rate: u32,
    channels: u16,
}

#[cfg(feature = "live-output")]
impl std::fmt::Debug for LiveAudioOutput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LiveAudioOutput")
            .field("sample_rate", &self.sample_rate)
            .field("channels", &self.channels)
            .finish()
    }
}

#[cfg(feature = "live-output")]
impl LiveAudioOutput {
    /// Opens the system's default output device and starts a non-blocking audio stream pulling
    /// stereo frames from `mixer`.
    ///
    /// Automatically synchronizes `mixer`'s output sample rate to match the hardware device.
    /// Gracefully returns `Err(AudioError::Output(_))` without panicking if no audio hardware
    /// is attached or stream initialization fails.
    pub fn start(mixer: Arc<Mutex<SoundMixer>>) -> Result<Self, AudioError> {
        use cpal::SampleFormat;
        use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

        let host = cpal::default_host();
        let device = host.default_output_device().ok_or_else(|| {
            AudioError::Output("no default audio output device available".to_owned())
        })?;

        let supported_config = device.default_output_config().map_err(|err| {
            AudioError::Output(format!("failed to query default output config: {err}"))
        })?;

        let sample_format = supported_config.sample_format();
        let stream_config: cpal::StreamConfig = supported_config.into();
        let sample_rate = stream_config.sample_rate.0;
        let channels = stream_config.channels;

        if sample_rate == 0 || channels == 0 {
            return Err(AudioError::Output(format!(
                "invalid audio output configuration: {sample_rate} Hz, {channels} channels"
            )));
        }

        {
            let mut guard = mixer
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            guard.set_sample_rate(sample_rate);
        }

        let stream = match sample_format {
            SampleFormat::F32 => build_f32_output_stream(&device, &stream_config, mixer)?,
            SampleFormat::I16 => build_typed_output_stream::<i16>(&device, &stream_config, mixer)?,
            SampleFormat::U16 => build_typed_output_stream::<u16>(&device, &stream_config, mixer)?,
            SampleFormat::I32 => build_typed_output_stream::<i32>(&device, &stream_config, mixer)?,
            SampleFormat::F64 => build_typed_output_stream::<f64>(&device, &stream_config, mixer)?,
            other => {
                return Err(AudioError::Output(format!(
                    "unsupported output sample format: {other:?}"
                )));
            }
        };

        stream.play().map_err(|err| {
            AudioError::Output(format!("failed to start audio output stream: {err}"))
        })?;

        Ok(Self {
            _stream: stream,
            sample_rate,
            channels,
        })
    }

    /// Output device sample rate in Hz.
    #[inline]
    pub const fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// Output device channel count.
    #[inline]
    pub const fn channels(&self) -> u16 {
        self.channels
    }
}

#[cfg(feature = "live-output")]
fn build_f32_output_stream(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    mixer: Arc<Mutex<SoundMixer>>,
) -> Result<cpal::Stream, AudioError> {
    use cpal::traits::DeviceTrait;

    let channels = usize::from(config.channels.max(1));
    let mut stereo_scratch: Vec<f32> = if channels == 2 {
        Vec::new()
    } else {
        Vec::with_capacity(4096)
    };

    device
        .build_output_stream(
            config,
            move |output: &mut [f32], _: &cpal::OutputCallbackInfo| {
                if channels == 2 {
                    if let Ok(mut guard) = mixer.try_lock() {
                        guard.mix(output);
                    } else {
                        output.fill(0.0);
                    }
                    return;
                }

                let frames = output.len() / channels;
                if frames == 0 {
                    return;
                }
                let stereo_len = frames * 2;
                if stereo_scratch.len() < stereo_len {
                    stereo_scratch.resize(stereo_len, 0.0);
                }
                let stereo = &mut stereo_scratch[..stereo_len];
                if let Ok(mut guard) = mixer.try_lock() {
                    guard.mix(stereo);
                } else {
                    stereo.fill(0.0);
                }

                if channels == 1 {
                    for (frame_idx, dst) in output.iter_mut().take(frames).enumerate() {
                        *dst = (stereo[frame_idx * 2] + stereo[frame_idx * 2 + 1]) * 0.5;
                    }
                } else {
                    for (frame_idx, frame_out) in output.chunks_exact_mut(channels).enumerate() {
                        frame_out[0] = stereo[frame_idx * 2];
                        frame_out[1] = stereo[frame_idx * 2 + 1];
                        frame_out[2..].fill(0.0);
                    }
                }
            },
            |_err| {},
            None,
        )
        .map_err(|err| AudioError::Output(format!("failed to build f32 output stream: {err}")))
}

#[cfg(feature = "live-output")]
fn build_typed_output_stream<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    mixer: Arc<Mutex<SoundMixer>>,
) -> Result<cpal::Stream, AudioError>
where
    T: cpal::SizedSample + cpal::FromSample<f32>,
{
    use cpal::traits::DeviceTrait;

    let channels = usize::from(config.channels.max(1));
    let mut stereo_scratch: Vec<f32> = Vec::with_capacity(4096);

    device
        .build_output_stream(
            config,
            move |output: &mut [T], _: &cpal::OutputCallbackInfo| {
                let frames = output.len() / channels;
                if frames == 0 {
                    return;
                }
                let stereo_len = frames * 2;
                if stereo_scratch.len() < stereo_len {
                    stereo_scratch.resize(stereo_len, 0.0);
                }
                let stereo = &mut stereo_scratch[..stereo_len];
                if let Ok(mut guard) = mixer.try_lock() {
                    guard.mix(stereo);
                } else {
                    stereo.fill(0.0);
                }

                match channels {
                    2 => {
                        for (dst, &src) in output.iter_mut().zip(stereo.iter()) {
                            *dst = T::from_sample(src);
                        }
                    }
                    1 => {
                        for (frame_idx, dst) in output.iter_mut().take(frames).enumerate() {
                            let mono = (stereo[frame_idx * 2] + stereo[frame_idx * 2 + 1]) * 0.5;
                            *dst = T::from_sample(mono);
                        }
                    }
                    _ => {
                        let silence = T::from_sample(0.0f32);
                        for (frame_idx, frame_out) in output.chunks_exact_mut(channels).enumerate()
                        {
                            frame_out[0] = T::from_sample(stereo[frame_idx * 2]);
                            frame_out[1] = T::from_sample(stereo[frame_idx * 2 + 1]);
                            frame_out[2..].fill(silence);
                        }
                    }
                }
            },
            |_err| {},
            None,
        )
        .map_err(|err| AudioError::Output(format!("failed to build output stream: {err}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::spatial::default_category_volumes;
    use std::sync::atomic::{AtomicU64, Ordering};

    const MONO_OGG: &[u8] = include_bytes!("../tests/fixtures/mono.ogg");
    const STEREO_OGG: &[u8] = include_bytes!("../tests/fixtures/stereo.ogg");

    static TEST_DIR_COUNTER: AtomicU64 = AtomicU64::new(0);

    struct TempAssetsDir {
        root: PathBuf,
    }

    impl TempAssetsDir {
        fn new(label: &str) -> Self {
            let id = TEST_DIR_COUNTER.fetch_add(1, Ordering::Relaxed);
            let root = std::env::temp_dir().join(format!(
                "valkyria_audio_engine_{label}_{}_{id}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(&root).expect("create temp assets dir");
            Self { root }
        }

        fn write_object(&self, hash: &str, bytes: &[u8]) {
            let dir = self.root.join("objects").join(&hash[..2]);
            std::fs::create_dir_all(&dir).expect("create object prefix dir");
            std::fs::write(dir.join(hash), bytes).expect("write hashed object");
        }

        fn write_index(&self, name: &str, json: &str) {
            let dir = self.root.join("indexes");
            std::fs::create_dir_all(&dir).expect("create indexes dir");
            std::fs::write(dir.join(format!("{name}.json")), json).expect("write index json");
        }
    }

    impl Drop for TempAssetsDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn resolves_loads_caches_and_mixes_real_ogg_sound_event() {
        let assets = TempAssetsDir::new("real_ogg");
        let stone_hash = "c52e7e5f29c82008b153c563a2a197c9f3f89894";
        let music_hash = "a1b2c3d4e5f60718293a4b5c6d7e8f9012345678";
        let sounds_hash = "11223344556677889900aabbccddeeff00112233";

        let sounds_json = r#"{
            "dig.stone": {
                "category": "block",
                "sounds": ["dig/stone1"]
            },
            "music.menu": {
                "category": "music",
                "sounds": [{ "name": "music/menu/menu1", "volume": 0.5, "stream": true }]
            }
        }"#;
        let index_json = format!(
            r#"{{
                "objects": {{
                    "minecraft/sounds/dig/stone1.ogg": {{ "hash": "{stone_hash}", "size": {} }},
                    "minecraft/sounds/music/menu/menu1.ogg": {{ "hash": "{music_hash}", "size": {} }},
                    "minecraft/sounds.json": {{ "hash": "{sounds_hash}", "size": {} }}
                }}
            }}"#,
            MONO_OGG.len(),
            STEREO_OGG.len(),
            sounds_json.len(),
        );

        assets.write_object(stone_hash, MONO_OGG);
        assets.write_object(music_hash, STEREO_OGG);
        assets.write_object(sounds_hash, sounds_json.as_bytes());
        assets.write_index("1.8", &index_json);

        let mut engine = SoundEngine::from_assets_dir(&assets.root, "1.8", 48_000)
            .expect("initialize SoundEngine from assets dir");

        // Listener at origin facing South (+Z); sound 4 blocks to the right (-X) => right channel only.
        let listener = ListenerPose::new([0.0, 64.0, 0.0], 0.0, 0.0);
        let req = SoundRequest::positional(
            "dig.stone",
            [-4.0, 64.0, 0.0],
            1.0,
            1.0,
            SoundCategory::Blocks,
        );
        let vols = default_category_volumes();

        assert_eq!(engine.cached_clip_count(), 0);
        let voice_id = engine
            .play_event(&listener, &req, &vols)
            .expect("play_event succeeds")
            .expect("voice started");
        assert_eq!(engine.cached_clip_count(), 1);
        assert_eq!(engine.active_voice_count(), 1);

        // Mix 512 stereo frames and verify right channel has decoded audio while left is silent.
        let mut out = vec![0.0f32; 512 * 2];
        engine.mix(&mut out);

        let max_left = out
            .chunks_exact(2)
            .map(|f| f[0].abs())
            .fold(0.0f32, f32::max);
        let max_right = out
            .chunks_exact(2)
            .map(|f| f[1].abs())
            .fold(0.0f32, f32::max);
        assert!(max_left < 1e-5, "expected silent left channel, got {max_left}");
        assert!(
            max_right > 0.05,
            "expected audible right channel, got {max_right}"
        );

        // Delete the file from disk to prove the second play uses the decoded clip cache.
        let object_path = assets
            .root
            .join("objects")
            .join(&stone_hash[..2])
            .join(stone_hash);
        std::fs::remove_file(&object_path).expect("remove cached ogg from disk");

        let req_left = SoundRequest::positional(
            "minecraft:dig.stone",
            [4.0, 64.0, 0.0],
            1.0,
            1.2,
            SoundCategory::Blocks,
        );
        assert!(engine.stop(voice_id));
        let voice2 = engine
            .play_event(&listener, &req_left, &vols)
            .expect("cached play_event succeeds")
            .expect("second voice started");
        assert!(voice2 != voice_id);

        engine.mix(&mut out);
        let max_left2 = out
            .chunks_exact(2)
            .map(|f| f[0].abs())
            .fold(0.0f32, f32::max);
        let max_right2 = out
            .chunks_exact(2)
            .map(|f| f[1].abs())
            .fold(0.0f32, f32::max);
        assert!(
            max_left2 > 0.05,
            "expected audible left channel, got {max_left2}"
        );
        assert!(
            max_right2 < 1e-5,
            "expected silent right channel, got {max_right2}"
        );

        // Also test non-positional stereo sound event with entry volume scaling.
        engine.stop_all();
        let req_music = SoundRequest::non_positional("music.menu", 1.0, 1.0, SoundCategory::Music);
        let music_voice = engine
            .play_event(&listener, &req_music, &vols)
            .expect("play stereo music")
            .expect("music voice started");
        assert_eq!(engine.cached_clip_count(), 2);
        engine.mix(&mut out);
        let music_peak = out.iter().map(|s| s.abs()).fold(0.0f32, f32::max);
        assert!(music_peak > 0.02, "expected audible stereo music");
        assert!(engine.stop(music_voice));
    }

    #[test]
    fn handles_unknown_events_out_of_range_and_invalid_ogg_gracefully() {
        let assets = TempAssetsDir::new("errors");
        let corrupt_hash = "deadbeef0123456789abcdef0123456789abcdef";
        assets.write_object(corrupt_hash, b"OggS_totally_corrupt_not_vorbis");

        let index_json = format!(
            r#"{{
                "objects": {{
                    "minecraft/sounds/bad/corrupt.ogg": {{ "hash": "{corrupt_hash}", "size": 31 }}
                }}
            }}"#
        );
        let sounds_json = r#"{
            "test.corrupt": {
                "category": "block",
                "sounds": ["bad/corrupt"]
            },
            "test.missing_asset": {
                "category": "block",
                "sounds": ["bad/not_in_index"]
            }
        }"#;

        let index = AssetIndex::from_json(&index_json).unwrap();
        let registry = SoundRegistry::from_json(sounds_json).unwrap();
        let mut engine = SoundEngine::new(&assets.root, index, registry, 48_000);
        let listener = ListenerPose::default();
        let vols = default_category_volumes();

        // Unknown event -> Ok(None), no error or panic.
        let req_unknown =
            SoundRequest::non_positional("does.not.exist", 1.0, 1.0, SoundCategory::Blocks);
        assert_eq!(
            engine.play_event(&listener, &req_unknown, &vols).unwrap(),
            None
        );

        // Beyond 16-block rolloff -> Ok(None) without even attempting decode.
        let req_far = SoundRequest::positional(
            "test.corrupt",
            [32.0, 0.0, 0.0],
            1.0,
            1.0,
            SoundCategory::Blocks,
        );
        assert_eq!(engine.play_event(&listener, &req_far, &vols).unwrap(), None);

        // Corrupt OGG within audible range -> Err(AudioError::Decode(_)), no panic.
        let req_corrupt =
            SoundRequest::non_positional("test.corrupt", 1.0, 1.0, SoundCategory::Blocks);
        assert!(matches!(
            engine.play_event(&listener, &req_corrupt, &vols),
            Err(AudioError::Decode(_))
        ));
        assert_eq!(engine.cached_clip_count(), 0);
        assert_eq!(engine.active_voice_count(), 0);

        // Missing asset in index -> Err(AudioError::MissingAsset { .. }).
        let req_missing =
            SoundRequest::non_positional("test.missing_asset", 1.0, 1.0, SoundCategory::Blocks);
        assert!(matches!(
            engine.play_event(&listener, &req_missing, &vols),
            Err(AudioError::MissingAsset { .. })
        ));
    }

    #[test]
    fn plays_cached_clip_with_category_volume_scaling() {
        let index = AssetIndex::default();
        let registry = SoundRegistry::from_json(
            r#"{
                "gui.button.press": {
                    "category": "master",
                    "sounds": [{ "name": "random/click", "volume": 0.5, "pitch": 1.5 }]
                }
            }"#,
        )
        .unwrap();

        let mut engine = SoundEngine::new(".", index, registry, 48_000);
        engine.cache_clip(
            "minecraft/sounds/random/click.ogg",
            Arc::new(PcmClip::mono(vec![1.0; 16], 48_000)),
        );

        let listener = ListenerPose::default();
        let mut vols = default_category_volumes();
        vols[SoundCategory::Master.index()] = 0.5;
        let req = SoundRequest::non_positional("gui.button.press", 1.0, 1.0, SoundCategory::Master);

        let id = engine
            .play_event(&listener, &req, &vols)
            .expect("play cached")
            .expect("voice started");
        assert_eq!(engine.active_voice_count(), 1);

        // Expected gain: 1.0 * entry_volume(0.5) * master(0.5) = 0.25 on both L and R.
        let mut out = [0.0f32; 8];
        engine.mix(&mut out);
        for &sample in &out {
            assert!((sample - 0.25).abs() < 1e-5, "expected 0.25, got {sample}");
        }

        assert!(engine.stop(id));
        assert_eq!(engine.reap_finished(), 1);
    }

    #[test]
    fn play_event_resolves_category_from_sounds_json() {
        let index = AssetIndex::default();
        let registry = SoundRegistry::from_json(
            r#"{
                "mob.zombie.say": {
                    "category": "hostile",
                    "sounds": ["mob/zombie/say1"]
                }
            }"#,
        )
        .unwrap();

        let mut engine = SoundEngine::new(".", index, registry, 48_000);
        engine.cache_clip(
            "minecraft/sounds/mob/zombie/say1.ogg",
            Arc::new(PcmClip::mono(vec![1.0; 16], 48_000)),
        );

        let listener = ListenerPose::default();
        let mut vols = default_category_volumes();
        vols[SoundCategory::Mobs.index()] = 0.25;

        // Caller passes Master (like S29 NamedSoundEffect), but sounds.json specifies "hostile".
        let req = SoundRequest::non_positional("mob.zombie.say", 1.0, 1.0, SoundCategory::Master);
        let id = engine
            .play_event(&listener, &req, &vols)
            .expect("play hostile sound")
            .expect("voice started");

        let mut out = [0.0f32; 8];
        engine.mix(&mut out);
        for &sample in &out {
            assert!((sample - 0.25).abs() < 1e-5, "expected 0.25, got {sample}");
        }
        assert!(engine.stop(id));

        // Muting Hostile prevents playback even when caller specifies Master.
        vols[SoundCategory::Mobs.index()] = 0.0;
        assert_eq!(engine.play_event(&listener, &req, &vols).unwrap(), None);
    }

    #[cfg(feature = "live-output")]
    #[test]
    fn live_audio_output_starts_or_errors_gracefully_without_panicking() {
        let mixer = Arc::new(Mutex::new(SoundMixer::new(48_000)));
        match LiveAudioOutput::start(mixer) {
            Ok(output) => {
                assert!(output.sample_rate() > 0);
                assert!(output.channels() > 0);
                drop(output);
            }
            Err(AudioError::Output(msg)) => {
                assert!(!msg.is_empty());
            }
            Err(other) => panic!("unexpected non-Output error: {other}"),
        }
    }
}
