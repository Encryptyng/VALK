//! Minecraft 1.8.9 audio asset indexing, OGG Vorbis decoding, 3D spatialization,
//! software stereo PCM mixing, and optional live `cpal` playback.

pub mod decode;
pub mod engine;
pub mod index;
pub mod live_engine;
pub mod mixer;
mod pack_zip;
pub mod spatial;

pub use decode::{decode_ogg_vorbis, load_ogg_file};
#[cfg(feature = "live-output")]
pub use engine::LiveAudioOutput;
pub use engine::SoundEngine;
pub use index::{
    AssetIndex, AssetObject, AudioError, SelectedSound, SoundEntry, SoundEntryType, SoundEventDef,
    SoundRegistry, sound_name_to_asset_key,
};
pub use live_engine::{MusicTicker, MusicType};
pub use mixer::{ChannelLayout, PcmClip, SoundMixer, VoiceId, VoiceParams};
pub use spatial::{
    DEFAULT_ROLLOFF_DISTANCE, ListenerPose, MAX_PITCH, MIN_PITCH, SoundCategory, SoundRequest,
    SpatialParams, clamp_pitch, compute_spatial_params, default_category_volumes, linear_attenuation, normalized_pitch, normalized_volume,
    rolloff_distance,
};
