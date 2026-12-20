//! OGG Vorbis audio decoding via `symphonia` into interleaved `f32` [`PcmClip`]s.

use std::io::{Cursor, ErrorKind};
use std::path::Path;

use symphonia::core::audio::{SampleBuffer, SignalSpec};
use symphonia::core::codecs::{CODEC_TYPE_NULL, CODEC_TYPE_VORBIS, DecoderOptions};
use symphonia::core::errors::Error as SymphoniaError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

use crate::index::AudioError;
use crate::mixer::{ChannelLayout, PcmClip};

/// Decodes an in-memory OGG Vorbis audio stream into an interleaved `f32` [`PcmClip`].
///
/// Preserves the exact source sample rate and channel layout (`Mono` or `Stereo`).
/// Returns an [`AudioError`] if the input is empty, corrupted, not a supported OGG Vorbis
/// stream, uses an unsupported channel count, or decodes to zero audio frames.
pub fn decode_ogg_vorbis(bytes: &[u8]) -> Result<PcmClip, AudioError> {
    if bytes.is_empty() {
        return Err(AudioError::Decode("empty OGG input".to_owned()));
    }

    let mss = MediaSourceStream::new(Box::new(Cursor::new(bytes.to_vec())), Default::default());

    let mut hint = Hint::new();
    hint.with_extension("ogg");

    let probed = symphonia::default::get_probe()
        .format(
            &hint,
            mss,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .map_err(|err| AudioError::Decode(err.to_string()))?;

    let mut format = probed.format;

    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec == CODEC_TYPE_VORBIS)
        .or_else(|| {
            format
                .default_track()
                .filter(|t| t.codec_params.codec != CODEC_TYPE_NULL)
        })
        .ok_or_else(|| AudioError::Decode("no supported audio track found".to_owned()))?;

    let track_id = track.id;
    let codec_params = track.codec_params.clone();

    let mut sample_rate = codec_params.sample_rate;
    let mut channel_layout = match codec_params.channels.map(|c| c.count()) {
        Some(1) => Some(ChannelLayout::Mono),
        Some(2) => Some(ChannelLayout::Stereo),
        Some(other) => return Err(AudioError::UnsupportedChannels(other)),
        None => None,
    };

    let mut decoder = symphonia::default::get_codecs()
        .make(&codec_params, &DecoderOptions::default())
        .map_err(|err| AudioError::Decode(err.to_string()))?;

    let mut sample_buf: Option<(SampleBuffer<f32>, SignalSpec, usize)> = None;
    let mut samples: Vec<f32> = Vec::new();

    loop {
        let packet = match format.next_packet() {
            Ok(packet) => packet,
            Err(SymphoniaError::IoError(err)) if err.kind() == ErrorKind::UnexpectedEof => break,
            Err(SymphoniaError::ResetRequired) => {
                decoder.reset();
                continue;
            }
            Err(err) => return Err(AudioError::Decode(err.to_string())),
        };

        if packet.track_id() != track_id {
            continue;
        }

        let decoded = match decoder.decode(&packet) {
            Ok(decoded) => decoded,
            Err(SymphoniaError::IoError(err)) if err.kind() == ErrorKind::UnexpectedEof => break,
            Err(SymphoniaError::ResetRequired) => {
                decoder.reset();
                continue;
            }
            Err(err) => return Err(AudioError::Decode(err.to_string())),
        };

        if decoded.frames() == 0 {
            continue;
        }

        let spec = *decoded.spec();
        let channels = spec.channels.count();
        let packet_layout = match channels {
            1 => ChannelLayout::Mono,
            2 => ChannelLayout::Stereo,
            other => return Err(AudioError::UnsupportedChannels(other)),
        };

        match channel_layout {
            Some(existing) if existing != packet_layout => {
                return Err(AudioError::Decode(format!(
                    "channel layout changed mid-stream from {:?} to {:?}",
                    existing, packet_layout
                )));
            }
            None => channel_layout = Some(packet_layout),
            Some(_) => {}
        }

        let rate = *sample_rate.get_or_insert(spec.rate);
        if rate != spec.rate {
            return Err(AudioError::Decode(format!(
                "sample rate changed mid-stream from {rate} Hz to {} Hz",
                spec.rate
            )));
        }

        let capacity_frames = decoded.capacity();
        let needs_new_buf = match &sample_buf {
            Some((_, prev_spec, prev_cap)) => *prev_spec != spec || *prev_cap < capacity_frames,
            None => true,
        };
        if needs_new_buf {
            sample_buf = Some((
                SampleBuffer::<f32>::new(capacity_frames as u64, spec),
                spec,
                capacity_frames,
            ));
        }

        if let Some((buf, _, _)) = sample_buf.as_mut() {
            buf.copy_interleaved_ref(decoded);
            samples.extend(
                buf.samples()
                    .iter()
                    .map(|&s| if s.is_finite() { s } else { 0.0 }),
            );
        }
    }

    let rate = sample_rate
        .filter(|&r| r > 0)
        .ok_or_else(|| AudioError::Decode("missing or invalid sample rate".to_owned()))?;
    let layout = channel_layout
        .ok_or_else(|| AudioError::Decode("missing channel layout metadata".to_owned()))?;

    if samples.is_empty() {
        return Err(AudioError::EmptyAudio);
    }

    let clip = match layout {
        ChannelLayout::Mono => PcmClip::mono(samples, rate),
        ChannelLayout::Stereo => PcmClip::stereo(samples, rate),
    };
    Ok(clip)
}

/// Reads an `.ogg` file from disk and decodes it via [`decode_ogg_vorbis`].
pub fn load_ogg_file(path: &Path) -> Result<PcmClip, AudioError> {
    let bytes = std::fs::read(path)?;
    decode_ogg_vorbis(&bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MONO_OGG: &[u8] = include_bytes!("../tests/fixtures/mono.ogg");
    const STEREO_OGG: &[u8] = include_bytes!("../tests/fixtures/stereo.ogg");

    #[test]
    fn decodes_valid_mono_and_stereo_ogg_vorbis() {
        let mono = decode_ogg_vorbis(MONO_OGG).expect("valid mono ogg");
        assert_eq!(mono.channels, ChannelLayout::Mono);
        assert_eq!(mono.sample_rate, 44_100);
        assert!(mono.frame_count() > 1000, "expected ~2205 frames, got {}", mono.frame_count());
        assert!(
            mono.samples.iter().any(|&s| s.abs() > 0.05),
            "decoded mono sine wave should contain non-silent audio"
        );
        assert!(mono.samples.iter().all(|s| s.is_finite()));

        let stereo = decode_ogg_vorbis(STEREO_OGG).expect("valid stereo ogg");
        assert_eq!(stereo.channels, ChannelLayout::Stereo);
        assert_eq!(stereo.sample_rate, 48_000);
        assert!(
            stereo.frame_count() > 1000,
            "expected ~2400 frames, got {}",
            stereo.frame_count()
        );
        assert_eq!(stereo.samples.len(), stereo.frame_count() * 2);
        assert!(
            stereo.samples.iter().any(|&s| s.abs() > 0.05),
            "decoded stereo sine wave should contain non-silent audio"
        );
        assert!(stereo.samples.iter().all(|s| s.is_finite()));
    }

    #[test]
    fn loads_ogg_file_from_disk_and_errors_on_missing_file() {
        let temp_path = std::env::temp_dir().join(format!(
            "valkyria_audio_decode_test_{}.ogg",
            std::process::id()
        ));
        std::fs::write(&temp_path, MONO_OGG).expect("write temp ogg");
        let clip = load_ogg_file(&temp_path).expect("load temp ogg");
        let _ = std::fs::remove_file(&temp_path);

        assert_eq!(clip.channels, ChannelLayout::Mono);
        assert_eq!(clip.sample_rate, 44_100);
        assert!(clip.frame_count() > 1000);

        let missing = std::env::temp_dir().join("valkyria_audio_definitely_missing_12345.ogg");
        assert!(matches!(load_ogg_file(&missing), Err(AudioError::Io(_))));
    }

    #[test]
    fn gracefully_rejects_invalid_and_corrupt_ogg_data() {
        assert!(matches!(decode_ogg_vorbis(&[]), Err(AudioError::Decode(_))));
        assert!(matches!(
            decode_ogg_vorbis(b"not an ogg file at all"),
            Err(AudioError::Decode(_))
        ));
        // Valid OggS magic header followed by garbage bytes.
        assert!(matches!(
            decode_ogg_vorbis(b"OggS\x00\x02corrupted_payload_bytes"),
            Err(AudioError::Decode(_))
        ));
        // Truncated header from a real OGG file.
        assert!(decode_ogg_vorbis(&MONO_OGG[..32]).is_err());
    }
}
