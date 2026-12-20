//! Zero-allocation real-time software stereo PCM mixer ready for `cpal` / WASAPI output.

use std::sync::Arc;

use crate::spatial::{
    DEFAULT_ROLLOFF_DISTANCE, ListenerPose, SoundCategory, clamp_pitch,
    compute_relative_stereo_gain, normalized_volume,
};

/// Default maximum number of concurrent active voices preallocated by [`SoundMixer::new`].
pub const DEFAULT_MAX_VOICES: usize = 64;

/// Channel layout of a decoded PCM audio clip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelLayout {
    /// Single-channel mono PCM (`[s0, s1, ...]`).
    Mono,
    /// Interleaved two-channel stereo PCM (`[l0, r0, l1, r1, ...]`).
    Stereo,
}

impl ChannelLayout {
    /// Number of samples per frame.
    #[inline]
    pub const fn channels(self) -> usize {
        match self {
            Self::Mono => 1,
            Self::Stereo => 2,
        }
    }
}

/// Shared immutable decoded `f32` PCM clip.
#[derive(Debug, Clone)]
pub struct PcmClip {
    pub samples: Arc<[f32]>,
    pub sample_rate: u32,
    pub channels: ChannelLayout,
}

impl PcmClip {
    /// Creates a mono `f32` PCM clip.
    pub fn mono(samples: impl Into<Arc<[f32]>>, sample_rate: u32) -> Self {
        Self {
            samples: samples.into(),
            sample_rate,
            channels: ChannelLayout::Mono,
        }
    }

    /// Creates an interleaved stereo `f32` PCM clip.
    pub fn stereo(samples: impl Into<Arc<[f32]>>, sample_rate: u32) -> Self {
        Self {
            samples: samples.into(),
            sample_rate,
            channels: ChannelLayout::Stereo,
        }
    }

    /// Total number of complete frames in this clip.
    #[inline]
    pub fn frame_count(&self) -> usize {
        self.samples.len() / self.channels.channels()
    }
}

/// Opaque handle identifying a playing voice inside a [`SoundMixer`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct VoiceId(u64);

impl VoiceId {
    /// Raw numeric identifier.
    #[inline]
    pub const fn raw(self) -> u64 {
        self.0
    }
}

/// Parameters used to start a new voice in [`SoundMixer::play`].
#[derive(Debug, Clone)]
pub struct VoiceParams {
    pub clip: PcmClip,
    pub left_gain: f32,
    pub right_gain: f32,
    pub pitch: f32,
    pub looping: bool,
    pub category: SoundCategory,
    pub base_volume: f32,
    pub position: Option<[f64; 3]>,
    pub rolloff: f32,
    pub record_pos: Option<[i32; 3]>,
}

impl VoiceParams {
    /// Creates a one-shot voice configuration with the given stereo gains and pitch.
    pub fn new(clip: PcmClip, left_gain: f32, right_gain: f32, pitch: f32) -> Self {
        let base_volume = sanitize_unit_volume(left_gain.max(right_gain));
        Self {
            clip,
            left_gain,
            right_gain,
            pitch,
            looping: false,
            category: SoundCategory::Master,
            base_volume,
            position: None,
            rolloff: DEFAULT_ROLLOFF_DISTANCE,
            record_pos: None,
        }
    }

    /// Enables or disables seamless looping for this voice.
    pub const fn with_looping(mut self, looping: bool) -> Self {
        self.looping = looping;
        self
    }

    /// Sets the [`SoundCategory`] used for live category volume updates.
    pub const fn with_category(mut self, category: SoundCategory) -> Self {
        self.category = category;
        self
    }

    /// Sets the unattenuated base volume (`clamp(volume * entry_volume, 0.0, 1.0)`)
    /// used when recomputing voice gains dynamically.
    pub const fn with_base_volume(mut self, base_volume: f32) -> Self {
        self.base_volume = base_volume;
        self
    }

    /// Sets the 3D world position for dynamic listener re-spatialization (`None` for 2D voices).
    pub const fn with_position(mut self, position: Option<[f64; 3]>) -> Self {
        self.position = position;
        self
    }

    /// Sets the linear rolloff distance in blocks for dynamic 3D attenuation.
    pub const fn with_rolloff(mut self, rolloff: f32) -> Self {
        self.rolloff = rolloff;
        self
    }

    /// Associates this voice with a jukebox block position for per-position record tracking.
    pub const fn with_record_pos(mut self, record_pos: Option<[i32; 3]>) -> Self {
        self.record_pos = record_pos;
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SlotState {
    Empty,
    /// Reserved for a `"stream": true` track decoding asynchronously on a background thread.
    Loading,
    Playing,
    Finished,
}

impl SlotState {
    #[inline]
    const fn is_active(self) -> bool {
        matches!(self, Self::Loading | Self::Playing)
    }
}

#[derive(Debug)]
struct VoiceSlot {
    state: SlotState,
    id: VoiceId,
    clip: Option<PcmClip>,
    cursor: f64,
    left_gain: f32,
    right_gain: f32,
    pitch: f32,
    looping: bool,
    category: SoundCategory,
    base_volume: f32,
    position: Option<[f64; 3]>,
    rolloff: f32,
    record_pos: Option<[i32; 3]>,
    event_tag: u64,
}

impl VoiceSlot {
    const fn empty() -> Self {
        Self {
            state: SlotState::Empty,
            id: VoiceId(0),
            clip: None,
            cursor: 0.0,
            left_gain: 0.0,
            right_gain: 0.0,
            pitch: 1.0,
            looping: false,
            category: SoundCategory::Master,
            base_volume: 1.0,
            position: None,
            rolloff: DEFAULT_ROLLOFF_DISTANCE,
            record_pos: None,
            event_tag: 0,
        }
    }
}

/// Preallocated software stereo PCM mixer with linear pitch resampling.
///
/// Designed for direct use inside a real-time `cpal` / WASAPI audio callback:
/// [`SoundMixer::mix`] performs **zero heap allocations and zero deallocations**.
/// Finished voice clips are retained in their slots until overwritten by [`SoundMixer::play`]
/// or explicitly released on a non-audio thread via [`SoundMixer::reap_finished`].
#[derive(Debug)]
pub struct SoundMixer {
    output_sample_rate: u32,
    next_id: u64,
    paused: bool,
    slots: Vec<VoiceSlot>,
}

impl SoundMixer {
    /// Creates a mixer for `output_sample_rate` Hz with [`DEFAULT_MAX_VOICES`] preallocated slots.
    pub fn new(output_sample_rate: u32) -> Self {
        Self::with_max_voices(output_sample_rate, DEFAULT_MAX_VOICES)
    }

    /// Creates a mixer with an explicit preallocated concurrent voice limit.
    pub fn with_max_voices(output_sample_rate: u32, max_voices: usize) -> Self {
        assert!(output_sample_rate > 0, "output sample rate must be > 0");
        let mut slots = Vec::with_capacity(max_voices);
        for _ in 0..max_voices {
            slots.push(VoiceSlot::empty());
        }
        Self {
            output_sample_rate,
            next_id: 1,
            paused: false,
            slots,
        }
    }

    /// Pauses or resumes all gameplay voices (`SoundManager.pauseAllSounds` / `resumeAllSounds`).
    /// Non-positional `Master` UI clicks still play while paused.
    #[inline]
    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
    }

    /// Returns `true` if gameplay voices are currently paused.
    #[inline]
    pub const fn is_paused(&self) -> bool {
        self.paused
    }

    /// Output sample rate in Hz.
    #[inline]
    pub const fn sample_rate(&self) -> u32 {
        self.output_sample_rate
    }

    /// Updates the output sample rate in Hz (e.g. to match a live hardware device).
    #[inline]
    pub fn set_sample_rate(&mut self, output_sample_rate: u32) {
        assert!(output_sample_rate > 0, "output sample rate must be > 0");
        self.output_sample_rate = output_sample_rate;
    }

    /// Maximum number of concurrent voices this mixer can hold.
    #[inline]
    pub fn max_voices(&self) -> usize {
        self.slots.len()
    }

    /// Number of voices currently active (`Playing` or asynchronously `Loading`).
    pub fn active_voice_count(&self) -> usize {
        self.slots
            .iter()
            .filter(|slot| slot.state.is_active())
            .count()
    }

    /// Starts playing a new voice in the first available (`Empty` or `Finished`) slot,
    /// or steals the lowest-priority/quietest/oldest stealable voice if the pool is full.
    ///
    /// Protected voices (`Music`, `Records`, non-positional `Master` UI clicks, and `Loading`
    /// streaming tracks) are never stolen. Pitch is clamped to vanilla 1.8.9's `[0.5, 2.0]` range.
    /// Returns `None` if no slot can be acquired or if the clip has zero frames or zero sample rate.
    pub fn play(&mut self, params: VoiceParams) -> Option<VoiceId> {
        self.play_with_tag(params, 0, 0)
    }

    /// Starts playing a new voice with optional anti-spam `event_tag` and per-event concurrency cap.
    ///
    /// - When `event_tag != 0` and the voice is non-protected:
    ///   1. Phase-aligned same-tick duplicates (same `event_tag`, elapsed `< 20 ms`, within `1.0`
    ///      block, and pitch delta `< 0.05`) are collapsed into the existing voice (boosting its
    ///      gain to the maximum) instead of stacking constructively and clipping.
    ///   2. If `max_same_event > 0` and that many voices with `event_tag` are already active,
    ///      the quietest/oldest instance of that event is replaced (or the new voice is suppressed
    ///      if it is quieter than all active instances and none are near completion).
    /// - When all mixer slots are active, steals the lowest-priority / quietest / oldest
    ///   non-protected voice so new gameplay sounds, music, and UI clicks are not dropped.
    pub fn play_with_tag(
        &mut self,
        params: VoiceParams,
        event_tag: u64,
        max_same_event: usize,
    ) -> Option<VoiceId> {
        if params.clip.frame_count() == 0 || params.clip.sample_rate == 0 {
            return None;
        }

        let left_gain = sanitize_gain(params.left_gain);
        let right_gain = sanitize_gain(params.right_gain);
        let pitch = clamp_pitch(params.pitch);
        let base_volume = sanitize_unit_volume(params.base_volume);
        let rolloff = if params.rolloff.is_finite() && params.rolloff > 0.0 {
            params.rolloff
        } else {
            DEFAULT_ROLLOFF_DISTANCE
        };
        let incoming_gain = left_gain.max(right_gain);
        let incoming_positional = params.position.is_some();
        let incoming_protected =
            is_protected_voice(SlotState::Playing, params.category, incoming_positional);

        let mut target_slot_idx: Option<usize> = None;

        if event_tag != 0 && !incoming_protected {
            // 1. Collapse phase-aligned same-tick duplicates at the same spot & pitch.
            for slot in &mut self.slots {
                if slot.state != SlotState::Playing || slot.event_tag != event_tag {
                    continue;
                }
                let Some(existing_clip) = slot.clip.as_ref() else {
                    continue;
                };
                let dup_window_frames = f64::from(existing_clip.sample_rate) * 0.020;
                if slot.cursor >= dup_window_frames {
                    continue;
                }
                if (slot.pitch - pitch).abs() >= 0.05 {
                    continue;
                }
                let pos_close = match (slot.position, params.position) {
                    (None, None) => true,
                    (Some(a), Some(b)) => {
                        let dx = a[0] - b[0];
                        let dy = a[1] - b[1];
                        let dz = a[2] - b[2];
                        (dx * dx + dy * dy + dz * dz) < 1.0
                    }
                    _ => false,
                };
                if pos_close {
                    slot.left_gain = slot.left_gain.max(left_gain);
                    slot.right_gain = slot.right_gain.max(right_gain);
                    slot.base_volume = slot.base_volume.max(base_volume);
                    return Some(slot.id);
                }
            }

            // 2. Enforce per-event concurrent voice cap so environmental/mob bursts cannot
            //    clip or saturate the mixer.
            if max_same_event > 0 {
                let mut same_count = 0usize;
                let mut victim: Option<(usize, f32, f32, u64)> = None;
                for (idx, slot) in self.slots.iter().enumerate() {
                    if !slot.state.is_active() || slot.event_tag != event_tag {
                        continue;
                    }
                    same_count += 1;
                    let gain = slot.left_gain.max(slot.right_gain);
                    let rem = slot_remaining_fraction(slot);
                    let score = gain * (0.5 + 0.5 * rem);
                    let replace_victim = match victim {
                        None => true,
                        Some((_, v_score, _, v_id)) => {
                            if (score - v_score).abs() > 1e-4 {
                                score < v_score
                            } else {
                                slot.id.raw() < v_id
                            }
                        }
                    };
                    if replace_victim {
                        victim = Some((idx, score, rem, slot.id.raw()));
                    }
                }
                if same_count >= max_same_event {
                    let (v_idx, v_score, v_rem, _) = victim?;
                    let v_gain = self.slots[v_idx].left_gain.max(self.slots[v_idx].right_gain);
                    if incoming_gain >= v_gain * 0.9 || v_rem < 0.5 || v_score <= 1e-4 {
                        target_slot_idx = Some(v_idx);
                    } else {
                        return None;
                    }
                }
            }
        }

        let slot_idx = match target_slot_idx {
            Some(idx) => idx,
            None => self.allocate_slot_index(
                params.category,
                incoming_positional,
                incoming_protected,
                incoming_gain,
            )?,
        };

        let id = VoiceId(self.next_id);
        self.next_id = self.next_id.wrapping_add(1).max(1);

        let slot = &mut self.slots[slot_idx];
        slot.state = SlotState::Playing;
        slot.id = id;
        slot.clip = Some(params.clip);
        slot.cursor = 0.0;
        slot.left_gain = left_gain;
        slot.right_gain = right_gain;
        slot.pitch = pitch;
        slot.looping = params.looping;
        slot.category = params.category;
        slot.base_volume = base_volume;
        slot.position = params.position;
        slot.rolloff = rolloff;
        slot.record_pos = params.record_pos;
        slot.event_tag = event_tag;

        Some(id)
    }

    /// Reserves a mixer slot in the `Loading` state for a `"stream": true` track decoding
    /// asynchronously on a background thread.
    ///
    /// The returned [`VoiceId`] is immediately reported as active by [`Self::is_playing`] and
    /// [`Self::is_record_playing_at`], tracks live listener/category volume updates, and can be
    /// cleanly cancelled via [`Self::stop`] or [`Self::stop_record_at`] before decode completes.
    /// If all slots are active, steals the lowest-priority/quietest/oldest non-protected voice
    /// so music and jukebox records are never dropped.
    pub fn reserve_streaming_voice(&mut self, params: VoiceParams) -> Option<VoiceId> {
        let left_gain = sanitize_gain(params.left_gain);
        let right_gain = sanitize_gain(params.right_gain);
        let slot_idx = self.allocate_slot_index(
            params.category,
            params.position.is_some(),
            true,
            left_gain.max(right_gain),
        )?;

        let id = VoiceId(self.next_id);
        self.next_id = self.next_id.wrapping_add(1).max(1);

        let slot = &mut self.slots[slot_idx];
        slot.state = SlotState::Loading;
        slot.id = id;
        slot.clip = None;
        slot.cursor = 0.0;
        slot.left_gain = left_gain;
        slot.right_gain = right_gain;
        slot.pitch = clamp_pitch(params.pitch);
        slot.looping = params.looping;
        slot.category = params.category;
        slot.base_volume = sanitize_unit_volume(params.base_volume);
        slot.position = params.position;
        slot.rolloff = if params.rolloff.is_finite() && params.rolloff > 0.0 {
            params.rolloff
        } else {
            DEFAULT_ROLLOFF_DISTANCE
        };
        slot.record_pos = params.record_pos;
        slot.event_tag = 0;

        Some(id)
    }

    /// Finds an inactive slot or, when full, steals the lowest-priority / quietest / oldest
    /// eligible non-protected voice slot.
    fn allocate_slot_index(
        &self,
        incoming_category: SoundCategory,
        incoming_positional: bool,
        incoming_protected: bool,
        incoming_gain: f32,
    ) -> Option<usize> {
        if let Some(free_idx) = self.slots.iter().position(|s| !s.state.is_active()) {
            return Some(free_idx);
        }

        let incoming_tier = voice_priority_tier(incoming_category, incoming_positional);
        let mut best: Option<(usize, bool, f32, u64)> = None;

        for (idx, slot) in self.slots.iter().enumerate() {
            let slot_positional = slot.position.is_some();
            if is_protected_voice(slot.state, slot.category, slot_positional) {
                continue;
            }
            let slot_tier = voice_priority_tier(slot.category, slot_positional);
            let slot_gain = slot.left_gain.max(slot.right_gain);
            let is_inaudible = slot_gain <= 1e-4;
            let remaining = slot_remaining_fraction(slot);

            let eligible = incoming_protected
                || is_inaudible
                || slot_tier <= incoming_tier
                || slot_gain < incoming_gain * 0.5
                || remaining < 0.2;
            if !eligible {
                continue;
            }

            let keep_score =
                f32::from(slot_tier) * (0.25 + 0.75 * slot_gain) * (0.5 + 0.5 * remaining);
            let slot_id = slot.id.raw();

            let is_better_victim = match best {
                None => true,
                Some((_, best_inaudible, best_score, best_id)) => {
                    if is_inaudible != best_inaudible {
                        is_inaudible
                    } else if (keep_score - best_score).abs() > 1e-4 {
                        keep_score < best_score
                    } else {
                        slot_id < best_id
                    }
                }
            };
            if is_better_victim {
                best = Some((idx, is_inaudible, keep_score, slot_id));
            }
        }

        best.map(|(idx, _, _, _)| idx)
    }

    /// Attaches a background-decoded [`PcmClip`] to a previously reserved streaming voice `id`.
    ///
    /// Returns `true` if `id` was still in the `Loading` state and transitioned to `Playing`.
    /// Returns `false` if the voice was stopped/cancelled while decoding or if `clip` is empty.
    pub fn attach_streaming_clip(&mut self, id: VoiceId, clip: PcmClip) -> bool {
        let Some(slot) = self
            .slots
            .iter_mut()
            .find(|s| s.state == SlotState::Loading && s.id == id)
        else {
            return false;
        };
        if clip.frame_count() == 0 || clip.sample_rate == 0 {
            slot.state = SlotState::Finished;
            slot.left_gain = 0.0;
            slot.right_gain = 0.0;
            slot.record_pos = None;
            slot.event_tag = 0;
            return false;
        }
        slot.clip = Some(clip);
        slot.cursor = 0.0;
        slot.state = SlotState::Playing;
        true
    }

    /// Marks a reserved `Loading` streaming voice as finished if background decoding failed.
    pub fn fail_streaming_voice(&mut self, id: VoiceId) {
        if let Some(slot) = self
            .slots
            .iter_mut()
            .find(|s| s.state == SlotState::Loading && s.id == id)
        {
            slot.state = SlotState::Finished;
            slot.left_gain = 0.0;
            slot.right_gain = 0.0;
            slot.record_pos = None;
            slot.event_tag = 0;
        }
    }

    /// Stops a playing or loading voice cleanly without deallocating its clip on the audio thread.
    pub fn stop(&mut self, id: VoiceId) -> bool {
        if let Some(slot) = self
            .slots
            .iter_mut()
            .find(|s| s.state.is_active() && s.id == id)
        {
            slot.state = SlotState::Finished;
            slot.left_gain = 0.0;
            slot.right_gain = 0.0;
            slot.record_pos = None;
            slot.event_tag = 0;
            true
        } else {
            false
        }
    }

    /// Marks all active (`Playing` or `Loading`) voices as finished and zeroes their gains.
    pub fn stop_all(&mut self) {
        for slot in &mut self.slots {
            if slot.state.is_active() {
                slot.state = SlotState::Finished;
                slot.left_gain = 0.0;
                slot.right_gain = 0.0;
                slot.record_pos = None;
                slot.event_tag = 0;
            }
        }
    }

    /// Updates the left and right stereo gains of an active voice.
    pub fn set_voice_gain(&mut self, id: VoiceId, left_gain: f32, right_gain: f32) -> bool {
        if let Some(slot) = self
            .slots
            .iter_mut()
            .find(|s| s.state.is_active() && s.id == id)
        {
            slot.left_gain = sanitize_gain(left_gain);
            slot.right_gain = sanitize_gain(right_gain);
            true
        } else {
            false
        }
    }

    /// Updates the pitch of an active voice (clamped to `[0.5, 2.0]`).
    pub fn set_voice_pitch(&mut self, id: VoiceId, pitch: f32) -> bool {
        if let Some(slot) = self
            .slots
            .iter_mut()
            .find(|s| s.state.is_active() && s.id == id)
        {
            slot.pitch = clamp_pitch(pitch);
            true
        } else {
            false
        }
    }

    /// Updates the live spatial position, unattenuated base volume, linear rolloff, stereo gains,
    /// and pitch of an active voice (used for moving/looping entity sounds such as minecarts and
    /// guardian attack beams).
    #[allow(clippy::too_many_arguments)]
    pub fn update_voice_state(
        &mut self,
        id: VoiceId,
        position: Option<[f64; 3]>,
        base_volume: f32,
        rolloff: f32,
        left_gain: f32,
        right_gain: f32,
        pitch: f32,
    ) -> bool {
        if let Some(slot) = self
            .slots
            .iter_mut()
            .find(|s| s.state.is_active() && s.id == id)
        {
            slot.position = position;
            slot.base_volume = sanitize_unit_volume(base_volume);
            slot.rolloff = if rolloff.is_finite() && rolloff > 0.0 {
                rolloff
            } else {
                DEFAULT_ROLLOFF_DISTANCE
            };
            slot.left_gain = sanitize_gain(left_gain);
            slot.right_gain = sanitize_gain(right_gain);
            slot.pitch = clamp_pitch(pitch);
            true
        } else {
            false
        }
    }

    /// Returns `true` if `id` is currently active (`Playing` or `Loading`).
    pub fn is_playing(&self, id: VoiceId) -> bool {
        self.slots
            .iter()
            .any(|s| s.state.is_active() && s.id == id)
    }

    /// Recomputes stereo gains for all active voices after a category or master volume change.
    ///
    /// Matches vanilla `SoundHandler.setSoundLevel` (`SoundHandler.java:192-198`) and
    /// `SoundManager.setSoundCategoryVolume` (`SoundManager.java:114-129`):
    /// - Setting `Master` volume to `<= 0.0` stops ALL currently active voices (including
    ///   background music and jukebox records) instead of muting them in place.
    /// - Setting a non-`Master` category to `<= 0.0` stops active voices in that category.
    /// Returns the number of voices stopped.
    pub fn update_category_volumes(
        &mut self,
        listener_pos: [f64; 3],
        listener_yaw_deg: f32,
        listener_pitch_deg: f32,
        category_volumes: &[f32; SoundCategory::COUNT],
    ) -> usize {
        let master_vol = category_volumes[SoundCategory::Master.index()];
        if !master_vol.is_finite() || master_vol <= 0.0 {
            let mut stopped = 0;
            for slot in &mut self.slots {
                if slot.state.is_active() {
                    slot.state = SlotState::Finished;
                    slot.left_gain = 0.0;
                    slot.right_gain = 0.0;
                    slot.record_pos = None;
                    slot.event_tag = 0;
                    stopped += 1;
                }
            }
            return stopped;
        }

        let listener_right =
            ListenerPose::new([0.0, 0.0, 0.0], listener_yaw_deg, listener_pitch_deg).right_vec();
        let mut stopped = 0;

        for slot in &mut self.slots {
            if !slot.state.is_active() {
                continue;
            }
            let cat_vol = category_volumes[slot.category.index()];
            if slot.category != SoundCategory::Master && (!cat_vol.is_finite() || cat_vol <= 0.0) {
                slot.state = SlotState::Finished;
                slot.left_gain = 0.0;
                slot.right_gain = 0.0;
                slot.record_pos = None;
                slot.event_tag = 0;
                stopped += 1;
                continue;
            }
            let effective_gain =
                normalized_volume(slot.base_volume, 1.0, slot.category, category_volumes);
            if effective_gain <= 0.0 {
                slot.left_gain = 0.0;
                slot.right_gain = 0.0;
                continue;
            }

            let rel_pos = slot.position.map(|p| {
                [
                    (p[0] - listener_pos[0]) as f32,
                    (p[1] - listener_pos[1]) as f32,
                    (p[2] - listener_pos[2]) as f32,
                ]
            });
            let (lg, rg) =
                compute_relative_stereo_gain(listener_right, rel_pos, slot.rolloff, effective_gain);
            slot.left_gain = sanitize_gain(lg);
            slot.right_gain = sanitize_gain(rg);
        }

        stopped
    }

    /// Dynamically recomputes left/right stereo panning and distance attenuation for all active
    /// positional 3D voices relative to the updated listener position and orientation.
    pub fn update_listener(
        &mut self,
        listener_pos: [f64; 3],
        listener_yaw_deg: f32,
        listener_pitch_deg: f32,
        category_volumes: &[f32; SoundCategory::COUNT],
    ) {
        let listener_right =
            ListenerPose::new([0.0, 0.0, 0.0], listener_yaw_deg, listener_pitch_deg).right_vec();

        for slot in &mut self.slots {
            if !slot.state.is_active() {
                continue;
            }
            let Some(world_pos) = slot.position else {
                continue;
            };
            let effective_gain =
                normalized_volume(slot.base_volume, 1.0, slot.category, category_volumes);
            let rel_pos = [
                (world_pos[0] - listener_pos[0]) as f32,
                (world_pos[1] - listener_pos[1]) as f32,
                (world_pos[2] - listener_pos[2]) as f32,
            ];
            let (lg, rg) = compute_relative_stereo_gain(
                listener_right,
                Some(rel_pos),
                slot.rolloff,
                effective_gain,
            );
            slot.left_gain = sanitize_gain(lg);
            slot.right_gain = sanitize_gain(rg);
        }
    }

    /// Stops any active jukebox record voice playing or loading at block coordinates `pos`.
    ///
    /// Returns `true` if at least one voice was stopped.
    pub fn stop_record_at(&mut self, pos: [i32; 3]) -> bool {
        let mut stopped = false;
        for slot in &mut self.slots {
            if slot.state.is_active() && slot.record_pos == Some(pos) {
                slot.state = SlotState::Finished;
                slot.left_gain = 0.0;
                slot.right_gain = 0.0;
                slot.record_pos = None;
                slot.event_tag = 0;
                stopped = true;
            }
        }
        stopped
    }

    /// Stops any active jukebox record voices inside chunk `(chunk_x, chunk_z)`.
    pub fn stop_records_in_chunk(&mut self, chunk_x: i32, chunk_z: i32) -> bool {
        let mut stopped = false;
        for slot in &mut self.slots {
            if slot.state.is_active()
                && let Some(pos) = slot.record_pos
                && (pos[0] >> 4) == chunk_x
                && (pos[2] >> 4) == chunk_z
            {
                slot.state = SlotState::Finished;
                slot.left_gain = 0.0;
                slot.right_gain = 0.0;
                slot.record_pos = None;
                slot.event_tag = 0;
                stopped = true;
            }
        }
        stopped
    }

    /// Returns `true` if a jukebox record voice is currently playing or loading at `pos`.
    pub fn is_record_playing_at(&self, pos: [i32; 3]) -> bool {
        self.slots
            .iter()
            .any(|s| s.state.is_active() && s.record_pos == Some(pos))
    }

    /// Releases `Arc` clip references held by finished slots.
    ///
    /// Call this periodically from a non-audio thread if clips are not cached elsewhere.
    pub fn reap_finished(&mut self) -> usize {
        let mut reaped = 0;
        for slot in &mut self.slots {
            if slot.state == SlotState::Finished {
                slot.clip = None;
                slot.position = None;
                slot.record_pos = None;
                slot.event_tag = 0;
                slot.state = SlotState::Empty;
                reaped += 1;
            }
        }
        reaped
    }

    /// Mixes all active voices into an interleaved stereo `output` buffer (`[L0, R0, L1, R1, ...]`).
    ///
    /// Clears `output`, sums all active voices using linear pitch resampling and per-voice stereo
    /// gains, and applies a smooth C1 soft-knee limiter into `[-1.0, 1.0]` to prevent harsh
    /// digital clipping when many voices overlap. Performs zero allocations and zero deallocations.
    pub fn mix(&mut self, output: &mut [f32]) {
        output.fill(0.0);
        self.mix_additive(output);
        for sample in output.iter_mut() {
            *sample = soft_limit(*sample);
        }
    }

    /// Additively mixes all active voices into an interleaved stereo `output` buffer without
    /// clearing or clamping. Performs zero allocations and zero deallocations.
    pub fn mix_additive(&mut self, output: &mut [f32]) {
        let out_frames = output.len() / 2;
        if out_frames == 0 {
            return;
        }
        let inv_out_rate = 1.0 / f64::from(self.output_sample_rate);

        for slot in &mut self.slots {
            if slot.state != SlotState::Playing {
                continue;
            }
            // Exact vanilla `SoundManager.pauseAllSounds`: freeze all non-UI gameplay voices while paused.
            if self.paused && !(slot.category == SoundCategory::Master && slot.position.is_none()) {
                continue;
            }
            let Some(clip) = slot.clip.as_ref() else {
                slot.state = SlotState::Finished;
                continue;
            };
            let frame_count = clip.frame_count();
            if frame_count == 0 {
                slot.state = SlotState::Finished;
                continue;
            }

            let step = f64::from(clip.sample_rate) * inv_out_rate * f64::from(slot.pitch);
            let left_gain = slot.left_gain;
            let right_gain = slot.right_gain;
            let frame_count_f = frame_count as f64;

            // Zero-gain fast path: advance playback cursor in O(1) without touching output samples.
            if left_gain <= 0.0 && right_gain <= 0.0 {
                let next_cursor = slot.cursor + step * (out_frames as f64);
                if next_cursor >= frame_count_f {
                    if slot.looping {
                        slot.cursor = next_cursor % frame_count_f;
                    } else {
                        slot.cursor = frame_count_f;
                        slot.state = SlotState::Finished;
                    }
                } else {
                    slot.cursor = next_cursor;
                }
                continue;
            }

            let samples = &clip.samples;
            let last_idx = frame_count - 1;

            match clip.channels {
                ChannelLayout::Mono => {
                    for frame in 0..out_frames {
                        let pos = slot.cursor;
                        if pos >= frame_count_f {
                            if slot.looping {
                                slot.cursor = pos % frame_count_f;
                            } else {
                                slot.state = SlotState::Finished;
                                break;
                            }
                        }

                        let cur = slot.cursor;
                        let idx0 = (cur as usize).min(last_idx);
                        let frac = (cur - idx0 as f64) as f32;
                        let idx1 = if idx0 < last_idx {
                            idx0 + 1
                        } else if slot.looping {
                            0
                        } else {
                            last_idx
                        };

                        let s0 = samples[idx0];
                        let s1 = samples[idx1];
                        let sample = s0 + (s1 - s0) * frac;

                        let out_i = frame * 2;
                        output[out_i] += sample * left_gain;
                        output[out_i + 1] += sample * right_gain;

                        slot.cursor = cur + step;
                    }
                }
                ChannelLayout::Stereo => {
                    let is_positional = slot.position.is_some();
                    for frame in 0..out_frames {
                        let pos = slot.cursor;
                        if pos >= frame_count_f {
                            if slot.looping {
                                slot.cursor = pos % frame_count_f;
                            } else {
                                slot.state = SlotState::Finished;
                                break;
                            }
                        }

                        let cur = slot.cursor;
                        let idx0 = (cur as usize).min(last_idx);
                        let frac = (cur - idx0 as f64) as f32;
                        let idx1 = if idx0 < last_idx {
                            idx0 + 1
                        } else if slot.looping {
                            0
                        } else {
                            last_idx
                        };

                        let base0 = idx0 * 2;
                        let base1 = idx1 * 2;
                        let l0 = samples[base0];
                        let r0 = samples[base0 + 1];
                        let l1 = samples[base1];
                        let r1 = samples[base1 + 1];

                        let l = l0 + (l1 - l0) * frac;
                        let r = r0 + (r1 - r0) * frac;

                        let out_i = frame * 2;
                        if is_positional {
                            let mono = (l + r) * 0.5;
                            output[out_i] += mono * left_gain;
                            output[out_i + 1] += mono * right_gain;
                        } else {
                            output[out_i] += l * left_gain;
                            output[out_i + 1] += r * right_gain;
                        }

                        slot.cursor = cur + step;
                    }
                }
            }

            if !slot.looping && slot.cursor >= frame_count_f {
                slot.state = SlotState::Finished;
            }
        }
    }
}

#[inline]
fn is_protected_voice(state: SlotState, category: SoundCategory, is_positional: bool) -> bool {
    state == SlotState::Loading
        || matches!(category, SoundCategory::Music | SoundCategory::Records)
        || (category == SoundCategory::Master && !is_positional)
}

#[inline]
const fn voice_priority_tier(category: SoundCategory, is_positional: bool) -> u8 {
    match category {
        SoundCategory::Music => 100,
        SoundCategory::Records => 95,
        SoundCategory::Master if !is_positional => 90,
        SoundCategory::Players => 50,
        SoundCategory::Master => 45,
        SoundCategory::Blocks => 40,
        SoundCategory::Mobs => 30,
        SoundCategory::Animals => 25,
        SoundCategory::Weather => 15,
        SoundCategory::Ambient => 10,
    }
}

#[inline]
fn slot_remaining_fraction(slot: &VoiceSlot) -> f32 {
    if slot.looping {
        return 1.0;
    }
    let Some(clip) = slot.clip.as_ref() else {
        return 1.0;
    };
    let frames = clip.frame_count();
    if frames == 0 {
        return 0.0;
    }
    (((frames as f64) - slot.cursor) / (frames as f64)).clamp(0.0, 1.0) as f32
}

/// C1-continuous quadratic soft-knee limiter preventing harsh digital clipping distortion.
///
/// - `|x| <= 0.80`: bit-exact unity linear gain (`y = x`).
/// - `0.80 < |x| < 1.20`: smooth C1 quadratic rolloff into `±1.0`.
/// - `|x| >= 1.20`: clean saturation at `±1.0`.
#[inline]
fn soft_limit(sample: f32) -> f32 {
    if !sample.is_finite() {
        return 0.0;
    }
    const KNEE_START: f32 = 0.80;
    const KNEE_WIDTH: f32 = 0.40;
    let abs = sample.abs();
    if abs <= KNEE_START {
        sample
    } else if abs >= KNEE_START + KNEE_WIDTH {
        sample.signum()
    } else {
        let u = (abs - KNEE_START) / KNEE_WIDTH;
        let limited = KNEE_START + KNEE_WIDTH * (u - 0.5 * u * u);
        limited.copysign(sample)
    }
}

#[inline]
fn sanitize_gain(gain: f32) -> f32 {
    if gain.is_finite() {
        gain.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

#[inline]
fn sanitize_unit_volume(volume: f32) -> f32 {
    if volume.is_finite() {
        volume.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixes_multiple_mono_voices_with_stereo_gains() {
        let mut mixer = SoundMixer::new(48_000);
        let clip_a = PcmClip::mono(vec![0.4; 4], 48_000);
        let clip_b = PcmClip::mono(vec![0.5; 2], 48_000);

        let id_a = mixer
            .play(VoiceParams::new(clip_a, 1.0, 0.25, 1.0))
            .expect("slot a");
        let id_b = mixer
            .play(VoiceParams::new(clip_b, 0.2, 0.8, 1.0))
            .expect("slot b");
        assert_eq!(mixer.active_voice_count(), 2);

        let mut out = [0.0f32; 10]; // 5 stereo frames
        mixer.mix(&mut out);

        // Frames 0..2: both voices active.
        // L = 0.4 * 1.0 + 0.5 * 0.2 = 0.50; R = 0.4 * 0.25 + 0.5 * 0.8 = 0.50.
        for f in 0..2 {
            assert!((out[f * 2] - 0.50).abs() < 1e-6);
            assert!((out[f * 2 + 1] - 0.50).abs() < 1e-6);
        }
        // Frames 2..4: only voice A active.
        // L = 0.40, R = 0.10.
        for f in 2..4 {
            assert!((out[f * 2] - 0.40).abs() < 1e-6);
            assert!((out[f * 2 + 1] - 0.10).abs() < 1e-6);
        }
        // Frame 4: both finished -> silence.
        assert_eq!(out[8], 0.0);
        assert_eq!(out[9], 0.0);

        assert!(!mixer.is_playing(id_a));
        assert!(!mixer.is_playing(id_b));
        assert_eq!(mixer.active_voice_count(), 0);
        assert_eq!(mixer.reap_finished(), 2);
    }

    #[test]
    fn linear_pitch_resampling_and_sample_rate_conversion() {
        // Ramp [0.0, 0.25, 0.5, 0.75, 1.0] at 48 kHz played at pitch 0.5 (half speed).
        let mut mixer = SoundMixer::new(48_000);
        let ramp = PcmClip::mono(vec![0.0, 0.25, 0.5, 0.75, 1.0], 48_000);
        mixer.play(VoiceParams::new(ramp, 1.0, 1.0, 0.5)).unwrap();

        let mut out = [0.0f32; 10]; // 5 frames -> positions 0.0, 0.5, 1.0, 1.5, 2.0
        mixer.mix(&mut out);

        let expected = [0.0, 0.125, 0.25, 0.375, 0.5];
        for (f, &exp) in expected.iter().enumerate() {
            assert!(
                (out[f * 2] - exp).abs() < 1e-6,
                "frame {f}: expected {exp}, got {}",
                out[f * 2]
            );
            assert!((out[f * 2 + 1] - exp).abs() < 1e-6);
        }

        // Pitch 2.0 at 24 kHz clip into 48 kHz mixer => step = (24000/48000)*2.0 = 1.0!
        let mut mixer2 = SoundMixer::new(48_000);
        let half_rate = PcmClip::mono(vec![0.1, 0.2, 0.3], 24_000);
        mixer2
            .play(VoiceParams::new(half_rate, 1.0, 0.5, 2.0))
            .unwrap();
        let mut out2 = [0.0f32; 6];
        mixer2.mix(&mut out2);
        assert!((out2[0] - 0.1).abs() < 1e-6);
        assert!((out2[1] - 0.05).abs() < 1e-6);
        assert!((out2[2] - 0.2).abs() < 1e-6);
        assert!((out2[4] - 0.3).abs() < 1e-6);
    }

    #[test]
    fn looping_stereo_clip_and_clamping() {
        let mut mixer = SoundMixer::with_max_voices(48_000, 2);
        let stereo_clip = PcmClip::stereo(vec![0.8, -0.8, 0.6, -0.6], 48_000);
        let v1 = mixer
            .play(VoiceParams::new(stereo_clip.clone(), 1.0, 1.0, 1.0).with_looping(true))
            .unwrap();
        let _v2 = mixer
            .play(VoiceParams::new(stereo_clip, 1.0, 1.0, 1.0).with_looping(true))
            .unwrap();
        // Pool is full (max_voices = 2).
        assert!(
            mixer
                .play(VoiceParams::new(PcmClip::mono(vec![1.0], 48_000), 1.0, 1.0, 1.0))
                .is_none()
        );

        let mut out = [0.0f32; 8]; // 4 frames (2 full loops of 2-frame clip)
        mixer.mix(&mut out);

        // 0.8 + 0.8 = 1.6 -> clamped to 1.0; -0.8 - 0.8 = -1.6 -> clamped to -1.0.
        assert_eq!(out[0], 1.0);
        assert_eq!(out[1], -1.0);
        assert_eq!(out[2], 1.0);
        assert_eq!(out[3], -1.0);
        // Wrapped back to frame 0!
        assert_eq!(out[4], 1.0);
        assert_eq!(out[5], -1.0);
        assert!(mixer.is_playing(v1));

        assert!(mixer.stop(v1));
        assert!(!mixer.is_playing(v1));
    }

    #[test]
    fn dynamic_voice_updates_and_spatial_integration() {
        use crate::spatial::{
            ListenerPose, SoundCategory, SoundRequest, compute_stereo_gain,
            default_category_volumes,
        };

        let listener = ListenerPose::new([0.0, 64.0, 0.0], 0.0, 0.0);
        let req = SoundRequest::positional(
            "dig.stone",
            [-4.0, 64.0, 0.0], // 4 blocks right (-X when facing +Z) => atten 0.75, pan +1
            1.0,
            1.5,
            SoundCategory::Blocks,
        );
        let (l_gain, r_gain) = compute_stereo_gain(&listener, &req, &default_category_volumes());

        let mut mixer = SoundMixer::new(48_000);
        let clip = PcmClip::mono(vec![1.0; 8], 48_000);
        let id = mixer
            .play(VoiceParams::new(clip, l_gain, r_gain, req.clamped_pitch()))
            .unwrap();

        let mut out = [0.0f32; 4]; // 2 frames
        mixer.mix(&mut out);
        assert!(out[0].abs() < 1e-5);
        assert!((out[1] - 0.75).abs() < 1e-5);

        // Dynamically re-pan to left channel and change pitch.
        assert!(mixer.set_voice_gain(id, 0.5, 0.0));
        assert!(mixer.set_voice_pitch(id, 0.5));
        mixer.mix(&mut out);
        assert!((out[0] - 0.5).abs() < 1e-5);
        assert_eq!(out[1], 0.0);

        mixer.stop_all();
        assert_eq!(mixer.active_voice_count(), 0);
    }

    #[test]
    fn mixer_recomputes_category_volumes_respatializes_3d_and_tracks_records() {
        use crate::spatial::default_category_volumes;

        let mut mixer = SoundMixer::new(48_000);
        let clip = PcmClip::mono(vec![1.0; 64], 48_000);
        let vols = default_category_volumes();

        let v_3d = mixer
            .play(
                VoiceParams::new(clip.clone(), 0.0, 0.75, 1.0)
                    .with_category(SoundCategory::Records)
                    .with_base_volume(1.0)
                    .with_position(Some([-4.0, 64.0, 0.0]))
                    .with_rolloff(16.0)
                    .with_record_pos(Some([-4, 64, 0])),
            )
            .unwrap();
        assert!(mixer.is_record_playing_at([-4, 64, 0]));

        // Turn listener 180 deg to face North -> -X moves from RIGHT to LEFT ear.
        mixer.update_listener([0.0, 64.0, 0.0], 180.0, 0.0, &vols);
        let mut out = [0.0f32; 4];
        mixer.mix(&mut out);
        assert!((out[0] - 0.75).abs() < 1e-5);
        assert!(out[1].abs() < 1e-5);

        // Halve Records category volume -> live gain immediately drops to 0.375.
        let mut half_vols = vols;
        half_vols[SoundCategory::Records.index()] = 0.5;
        assert_eq!(
            mixer.update_category_volumes([0.0, 64.0, 0.0], 180.0, 0.0, &half_vols),
            0
        );
        mixer.mix(&mut out);
        assert!((out[0] - 0.375).abs() < 1e-5);
        assert!(out[1].abs() < 1e-5);

        // Stop by record_pos works cleanly.
        assert!(mixer.stop_record_at([-4, 64, 0]));
        assert!(!mixer.is_playing(v_3d));
        assert!(!mixer.is_record_playing_at([-4, 64, 0]));

        // Setting category volume to 0.0 stops active voices in that category.
        let v_hostile = mixer
            .play(
                VoiceParams::new(clip, 1.0, 1.0, 1.0)
                    .with_category(SoundCategory::Mobs)
                    .with_base_volume(1.0),
            )
            .unwrap();
        let mut muted_mobs = vols;
        muted_mobs[SoundCategory::Mobs.index()] = 0.0;
        assert_eq!(
            mixer.update_category_volumes([0.0, 64.0, 0.0], 0.0, 0.0, &muted_mobs),
            1
        );
        assert!(!mixer.is_playing(v_hostile));
    }

    #[test]
    fn mixer_clamps_gains_skips_zero_gain_and_handles_streaming_lifecycle() {
        let mut mixer = SoundMixer::new(48_000);
        // Gains > 1.0 clamp cleanly to 1.0; NaN/negative become 0.0.
        let clip = PcmClip::mono(vec![0.5; 4], 48_000);
        let v_hi = mixer
            .play(VoiceParams::new(clip.clone(), 5.0, f32::NAN, 1.0))
            .unwrap();
        let mut out = [0.0f32; 4]; // 2 frames
        mixer.mix(&mut out);
        assert!((out[0] - 0.5).abs() < 1e-6);
        assert_eq!(out[1], 0.0);
        assert!(mixer.stop(v_hi));
        assert!(!mixer.is_playing(v_hi));

        // Zero-gain voice advances cursor and finishes cleanly in O(1) without contributing output.
        let v_zero = mixer
            .play(VoiceParams::new(clip.clone(), 0.0, 0.0, 1.0))
            .unwrap();
        let mut silent = [0.0f32; 16]; // 8 frames > 4 frame clip
        mixer.mix(&mut silent);
        assert!(silent.iter().all(|&s| s == 0.0));
        assert!(!mixer.is_playing(v_zero));

        // Streaming voice reservation -> attach -> play lifecycle & early cancellation.
        let placeholder = PcmClip::mono(Vec::<f32>::new(), 48_000);
        let v_stream = mixer
            .reserve_streaming_voice(VoiceParams::new(placeholder.clone(), 0.8, 0.8, 1.0))
            .unwrap();
        assert!(mixer.is_playing(v_stream));
        mixer.mix(&mut out);
        assert!(out.iter().all(|&s| s == 0.0));
        assert!(mixer.attach_streaming_clip(v_stream, clip.clone()));
        mixer.mix(&mut out);
        assert!((out[0] - 0.4).abs() < 1e-6);

        // Cancelled loading voice rejects late clip attachment.
        let v_cancel = mixer
            .reserve_streaming_voice(VoiceParams::new(placeholder, 1.0, 1.0, 1.0))
            .unwrap();
        assert!(mixer.stop(v_cancel));
        assert!(!mixer.attach_streaming_clip(v_cancel, clip));
    }

    #[test]
    fn voice_stealing_protects_music_and_ui_and_steals_quietest_low_priority() {
        let mut mixer = SoundMixer::with_max_voices(48_000, 4);
        let clip = PcmClip::mono(vec![0.4; 4096], 48_000);

        // Fill all 4 slots: Music (protected), UI click (protected), loud Blocks, quiet Ambient.
        let v_music = mixer
            .play(
                VoiceParams::new(clip.clone(), 0.8, 0.8, 1.0)
                    .with_category(SoundCategory::Music),
            )
            .expect("music slot");
        let v_ui = mixer
            .play(
                VoiceParams::new(clip.clone(), 0.25, 0.25, 1.0)
                    .with_category(SoundCategory::Master),
            )
            .expect("ui click slot");
        let v_block = mixer
            .play(
                VoiceParams::new(clip.clone(), 0.8, 0.8, 1.0)
                    .with_category(SoundCategory::Blocks)
                    .with_position(Some([1.0, 64.0, 0.0])),
            )
            .expect("block slot");
        let v_ambient = mixer
            .play(
                VoiceParams::new(clip.clone(), 0.2, 0.2, 1.0)
                    .with_category(SoundCategory::Ambient)
                    .with_position(Some([8.0, 64.0, 0.0])),
            )
            .expect("ambient slot");
        assert_eq!(mixer.active_voice_count(), 4);

        // New Player hurt sound must steal the quiet Ambient voice, preserving Music, UI, and Block!
        let v_hurt = mixer
            .play(
                VoiceParams::new(clip.clone(), 1.0, 1.0, 1.0)
                    .with_category(SoundCategory::Players)
                    .with_position(Some([0.0, 64.0, 0.0])),
            )
            .expect("player hurt steals ambient");
        assert!(mixer.is_playing(v_music));
        assert!(mixer.is_playing(v_ui));
        assert!(mixer.is_playing(v_block));
        assert!(mixer.is_playing(v_hurt));
        assert!(!mixer.is_playing(v_ambient));

        // New streaming music reservation steals the lower-priority Block voice, never Music/UI.
        let placeholder = PcmClip::mono(Vec::<f32>::new(), 48_000);
        let v_stream = mixer
            .reserve_streaming_voice(
                VoiceParams::new(placeholder, 1.0, 1.0, 1.0).with_category(SoundCategory::Records),
            )
            .expect("streaming record steals block");
        assert!(mixer.is_playing(v_music));
        assert!(mixer.is_playing(v_ui));
        assert!(mixer.is_playing(v_hurt));
        assert!(mixer.is_playing(v_stream));
        assert!(!mixer.is_playing(v_block));
    }

    #[test]
    fn anti_spam_collapses_same_tick_duplicates_and_caps_concurrent_events() {
        let mut mixer = SoundMixer::new(48_000);
        let clip = PcmClip::mono(vec![0.5; 4096], 48_000);
        let rain_tag = 0x1234_5678u64;

        // Same-tick duplicate at same position collapses into existing voice (boosting gain).
        let v1 = mixer
            .play_with_tag(
                VoiceParams::new(clip.clone(), 0.3, 0.3, 1.0)
                    .with_category(SoundCategory::Weather)
                    .with_position(Some([2.0, 64.0, 2.0])),
                rain_tag,
                4,
            )
            .expect("first rain");
        let v1_dup = mixer
            .play_with_tag(
                VoiceParams::new(clip.clone(), 0.6, 0.6, 1.0)
                    .with_category(SoundCategory::Weather)
                    .with_position(Some([2.2, 64.0, 2.1])),
                rain_tag,
                4,
            )
            .expect("collapsed rain");
        assert_eq!(v1, v1_dup);
        assert_eq!(mixer.active_voice_count(), 1);

        // Distinct positions up to cap (4) all play, 5th louder voice replaces quietest without exceeding 4.
        for i in 1..=5 {
            let x = f64::from(i) * 3.0;
            let gain = 0.2 + 0.1 * (i as f32);
            let _ = mixer.play_with_tag(
                VoiceParams::new(clip.clone(), gain, gain, 1.0)
                    .with_category(SoundCategory::Weather)
                    .with_position(Some([x, 64.0, 0.0])),
                rain_tag,
                4,
            );
        }
        assert_eq!(mixer.active_voice_count(), 4);
    }

    #[test]
    fn soft_limiter_is_linear_below_knee_smooth_in_knee_and_bounded() {
        assert_eq!(soft_limit(0.0), 0.0);
        assert_eq!(soft_limit(0.75), 0.75);
        assert_eq!(soft_limit(-0.80), -0.80);
        let mid = soft_limit(1.0);
        assert!((mid - 0.95).abs() < 1e-6, "expected 0.95 at knee midpoint, got {mid}");
        assert_eq!(soft_limit(1.20), 1.0);
        assert_eq!(soft_limit(5.0), 1.0);
        assert_eq!(soft_limit(-5.0), -1.0);
        assert_eq!(soft_limit(f32::NAN), 0.0);
        assert_eq!(soft_limit(f32::INFINITY), 0.0);
    }

    #[test]
    fn master_zero_stops_all_active_voices_including_music_and_records() {
        use crate::spatial::default_category_volumes;

        let mut mixer = SoundMixer::new(48_000);
        let clip = PcmClip::mono(vec![0.2, 0.4, 0.6, 0.8], 48_000);
        let vols = default_category_volumes();

        let v_music = mixer
            .play(
                VoiceParams::new(clip.clone(), 1.0, 1.0, 1.0)
                    .with_category(SoundCategory::Music)
                    .with_base_volume(1.0)
                    .with_looping(true),
            )
            .unwrap();
        let v_record = mixer
            .play(
                VoiceParams::new(clip.clone(), 1.0, 1.0, 1.0)
                    .with_category(SoundCategory::Records)
                    .with_base_volume(1.0)
                    .with_position(Some([0.0, 64.0, 0.0]))
                    .with_rolloff(64.0)
                    .with_record_pos(Some([0, 64, 0]))
                    .with_looping(true),
            )
            .unwrap();
        let v_block = mixer
            .play(
                VoiceParams::new(clip, 1.0, 1.0, 1.0)
                    .with_category(SoundCategory::Blocks)
                    .with_base_volume(1.0),
            )
            .unwrap();
        assert_eq!(mixer.active_voice_count(), 3);

        // Vanilla SoundHandler.java:192-198: Master <= 0.0 calls stopAllSounds(), stopping
        // every active voice (including background music, jukebox records, and gameplay SFX).
        let mut muted_master = vols;
        muted_master[SoundCategory::Master.index()] = 0.0;
        assert_eq!(
            mixer.update_category_volumes([0.0, 64.0, 0.0], 0.0, 0.0, &muted_master),
            3
        );
        assert!(!mixer.is_playing(v_music));
        assert!(!mixer.is_playing(v_record));
        assert!(!mixer.is_playing(v_block));
        assert!(!mixer.is_record_playing_at([0, 64, 0]));
        assert_eq!(mixer.active_voice_count(), 0);

        let mut out = [0.0f32; 4];
        mixer.mix(&mut out);
        assert!(out.iter().all(|&s| s == 0.0));

        // Raising Master back to 0.5 does NOT resurrect previously stopped voices.
        let mut resumed_master = vols;
        resumed_master[SoundCategory::Master.index()] = 0.5;
        assert_eq!(
            mixer.update_category_volumes([0.0, 64.0, 0.0], 0.0, 0.0, &resumed_master),
            0
        );
        assert_eq!(mixer.active_voice_count(), 0);
        mixer.mix(&mut out);
        assert!(out.iter().all(|&s| s == 0.0));
    }

    #[test]
    fn positional_stereo_clip_downmixes_to_mono_before_panning() {
        let mut mixer = SoundMixer::new(48_000);
        // Hard-panned left-only stereo clip: L=1.0, R=0.0.
        let hard_left_clip = PcmClip::stereo(vec![1.0, 0.0, 1.0, 0.0], 48_000);

        // Positional voice panned fully right (left_gain=0.0, right_gain=0.8) must downmix to
        // mono (0.5) before panning so the right ear receives 0.4 instead of silence!
        let _v_pos = mixer
            .play(
                VoiceParams::new(hard_left_clip.clone(), 0.0, 0.8, 1.0)
                    .with_position(Some([-4.0, 64.0, 0.0])),
            )
            .unwrap();
        let mut out_pos = [0.0f32; 4];
        mixer.mix(&mut out_pos);
        assert!(out_pos[0].abs() < 1e-6);
        assert!((out_pos[1] - 0.4).abs() < 1e-6, "expected downmixed 0.4, got {}", out_pos[1]);

        // Non-positional voice preserves independent stereo channels (L=1.0*0.0=0.0, R=0.0*0.8=0.0).
        let _v_2d = mixer
            .play(VoiceParams::new(hard_left_clip, 0.0, 0.8, 1.0))
            .unwrap();
        let mut out_2d = [0.0f32; 4];
        mixer.mix(&mut out_2d);
        assert!(out_2d.iter().all(|&s| s.abs() < 1e-6));
    }
}
