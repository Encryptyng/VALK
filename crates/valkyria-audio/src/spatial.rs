//! Vanilla Minecraft 1.8.9 `SoundManager` 3D spatialization, rolloff attenuation, and stereo panning.

use std::f32::consts::FRAC_PI_4;

pub use valkyria_core::SoundCategory;

/// Vanilla 1.8.9 default linear rolloff distance in blocks (`SoundManager.java`).
pub const DEFAULT_ROLLOFF_DISTANCE: f32 = 16.0;

/// Vanilla 1.8.9 minimum normalized sound pitch (`SoundManager.getNormalizedPitch`).
pub const MIN_PITCH: f32 = 0.5;

/// Vanilla 1.8.9 maximum normalized sound pitch (`SoundManager.getNormalizedPitch`).
pub const MAX_PITCH: f32 = 2.0;

/// Degrees-to-radians constant matching vanilla `0.017453292F`.
const DEG_TO_RAD: f32 = std::f32::consts::PI / 180.0;

/// Near-field distance radius (in blocks) over which positional stereo panning blends smoothly
/// from centered full gain `(total_gain, total_gain)` at the listener's coordinates into
/// constant-power stereo panning, avoiding any sudden `+3 dB` center-pan jump at `1e-4`.
const NEAR_FIELD_BLEND_RADIUS: f32 = 0.5;

/// Computes smooth stereo `(left_gain, right_gain)` and blended `pan` for a positional sound
/// with `distance >= 1e-4`, applying a C1 smoothstep blend across `[1e-4, NEAR_FIELD_BLEND_RADIUS]`.
#[inline]
fn blend_near_field_pan(distance: f32, total_gain: f32, raw_pan: f32) -> (f32, f32, f32) {
    let angle = (raw_pan + 1.0) * FRAC_PI_4;
    let far_left = total_gain * angle.cos();
    let far_right = total_gain * angle.sin();
    if distance >= NEAR_FIELD_BLEND_RADIUS {
        return (far_left, far_right, raw_pan);
    }
    let u = ((distance - 1e-4) / (NEAR_FIELD_BLEND_RADIUS - 1e-4)).clamp(0.0, 1.0);
    let blend = u * u * (3.0 - 2.0 * u);
    let left_gain = total_gain + (far_left - total_gain) * blend;
    let right_gain = total_gain + (far_right - total_gain) * blend;
    (left_gain, right_gain, raw_pan * blend)
}

/// Returns a default `[f32; 9]` category volume array with every category set to `1.0`.
#[inline]
pub const fn default_category_volumes() -> [f32; SoundCategory::COUNT] {
    [1.0; SoundCategory::COUNT]
}

/// Listener position and Euler view angles matching vanilla 1.8.9 `EntityPlayer` coordinates.
///
/// In Minecraft's right-handed world space (`+X` East, `+Y` Up, `+Z` South):
/// - `yaw_deg = 0` faces South (`+Z`), `90` faces West (`-X`), `180` faces North (`-Z`), `-90` faces East (`+X`).
/// - `pitch_deg = 0` is level, `-90` looks straight up (`+Y`), `+90` looks straight down (`-Y`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ListenerPose {
    pub pos: [f32; 3],
    pub yaw_deg: f32,
    pub pitch_deg: f32,
}

impl ListenerPose {
    /// Creates a new listener pose.
    #[inline]
    pub const fn new(pos: [f32; 3], yaw_deg: f32, pitch_deg: f32) -> Self {
        Self {
            pos,
            yaw_deg,
            pitch_deg,
        }
    }

    /// Forward look unit vector computed identically to `SoundManager.setListener`.
    #[inline]
    pub fn look_vec(&self) -> [f32; 3] {
        let yaw_rad = (self.yaw_deg + 90.0) * DEG_TO_RAD;
        let pitch_rad = -self.pitch_deg * DEG_TO_RAD;
        let cos_yaw = yaw_rad.cos();
        let sin_yaw = yaw_rad.sin();
        let cos_pitch = pitch_rad.cos();
        let sin_pitch = pitch_rad.sin();
        [cos_yaw * cos_pitch, sin_pitch, sin_yaw * cos_pitch]
    }

    /// Up unit vector computed identically to `SoundManager.setListener`.
    #[inline]
    pub fn up_vec(&self) -> [f32; 3] {
        let yaw_rad = (self.yaw_deg + 90.0) * DEG_TO_RAD;
        let up_pitch_rad = (-self.pitch_deg + 90.0) * DEG_TO_RAD;
        let cos_yaw = yaw_rad.cos();
        let sin_yaw = yaw_rad.sin();
        let cos_up = up_pitch_rad.cos();
        let sin_up = up_pitch_rad.sin();
        [cos_yaw * cos_up, sin_up, sin_yaw * cos_up]
    }

    /// Right-hand unit vector (`look × up`) pointing to the listener's right ear.
    ///
    /// - Facing South (`yaw = 0°`, `+Z`): right is West (`-1, 0, 0`).
    /// - Facing West (`yaw = 90°`, `-X`): right is North (`0, 0, -1`).
    /// - Facing North (`yaw = 180°`, `-Z`): right is East (`+1, 0, 0`).
    /// - Facing East (`yaw = -90°`, `+X`): right is South (`0, 0, +1`).
    #[inline]
    pub fn right_vec(&self) -> [f32; 3] {
        let look = self.look_vec();
        let up = self.up_vec();
        let rx = look[1] * up[2] - look[2] * up[1];
        let ry = look[2] * up[0] - look[0] * up[2];
        let rz = look[0] * up[1] - look[1] * up[0];
        let len = (rx * rx + ry * ry + rz * rz).sqrt();
        if len > 1e-6 {
            [rx / len, ry / len, rz / len]
        } else {
            [1.0, 0.0, 0.0]
        }
    }
}

/// Request to play a sound event, optionally positioned in 3D world space.
#[derive(Debug, Clone, PartialEq)]
pub struct SoundRequest {
    pub event: String,
    pub pos: Option<[f32; 3]>,
    pub volume: f32,
    pub pitch: f32,
    pub category: SoundCategory,
}

impl SoundRequest {
    /// Creates a new positional 3D sound request.
    pub fn positional(
        event: impl Into<String>,
        pos: [f32; 3],
        volume: f32,
        pitch: f32,
        category: SoundCategory,
    ) -> Self {
        Self {
            event: event.into(),
            pos: Some(pos),
            volume,
            pitch,
            category,
        }
    }

    /// Creates a non-positional (2D / UI / music) sound request.
    pub fn non_positional(
        event: impl Into<String>,
        volume: f32,
        pitch: f32,
        category: SoundCategory,
    ) -> Self {
        Self {
            event: event.into(),
            pos: None,
            volume,
            pitch,
            category,
        }
    }

    /// Returns this request's pitch clamped to vanilla's `0.5..=2.0` range.
    #[inline]
    pub fn clamped_pitch(&self) -> f32 {
        clamp_pitch(self.pitch)
    }
}

/// Full spatialization breakdown produced by [`compute_spatial_params`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpatialParams {
    pub left_gain: f32,
    pub right_gain: f32,
    pub pitch: f32,
    pub distance: f32,
    pub rolloff: f32,
    pub attenuation: f32,
    pub pan: f32,
}

/// Clamps pitch to vanilla 1.8.9's `[0.5, 2.0]` range (`SoundManager.getNormalizedPitch`).
#[inline]
pub fn clamp_pitch(pitch: f32) -> f32 {
    if pitch.is_nan() {
        1.0
    } else {
        pitch.clamp(MIN_PITCH, MAX_PITCH)
    }
}

/// Computes vanilla's normalized pitch from request pitch and sound-pool entry pitch.
#[inline]
pub fn normalized_pitch(request_pitch: f32, entry_pitch: f32) -> f32 {
    clamp_pitch(request_pitch * entry_pitch)
}

/// Computes vanilla 1.8.9's linear rolloff distance (`SoundManager.playSound`).
///
/// Returns `max(16.0, volume * 16.0)` when `volume > 1.0`, and `16.0` otherwise.
/// Non-finite volumes safely fall back to `16.0`, and extremely large finite volumes are
/// capped to keep attenuation math finite.
#[inline]
pub fn rolloff_distance(volume: f32) -> f32 {
    if !volume.is_finite() || volume <= 1.0 {
        DEFAULT_ROLLOFF_DISTANCE
    } else {
        DEFAULT_ROLLOFF_DISTANCE.max((volume * DEFAULT_ROLLOFF_DISTANCE).min(1.0e12))
    }
}

/// Computes vanilla's linear distance attenuation factor in `[0.0, 1.0]`.
#[inline]
pub fn linear_attenuation(distance: f32, volume: f32) -> f32 {
    let rolloff = rolloff_distance(volume);
    if !distance.is_finite() || distance >= rolloff {
        return 0.0;
    }
    if distance <= 0.0 {
        return 1.0;
    }
    (1.0 - distance / rolloff).clamp(0.0, 1.0)
}

/// Computes vanilla's normalized volume (`clamp(volume * entry_volume, 0.0, 1.0) * category * master`).
///
/// Matches `SoundManager.getNormalizedVolume` combined with `sndSystem.setMasterVolume`.
/// When `category == SoundCategory::Master`, the master slider is applied once (not squared).
#[inline]
pub fn normalized_volume(
    volume: f32,
    entry_volume: f32,
    category: SoundCategory,
    category_volumes: &[f32; SoundCategory::COUNT],
) -> f32 {
    let raw_master = category_volumes[SoundCategory::Master.index()];
    if !raw_master.is_finite() || raw_master <= 0.0 {
        return 0.0;
    }
    let master = raw_master.clamp(0.0, 1.0);
    let cat_scale = if category == SoundCategory::Master {
        1.0
    } else {
        let raw_cat = category_volumes[category.index()];
        if !raw_cat.is_finite() || raw_cat <= 0.0 {
            return 0.0;
        }
        raw_cat.clamp(0.0, 1.0)
    };
    if !volume.is_finite() || !entry_volume.is_finite() || volume <= 0.0 || entry_volume <= 0.0 {
        return 0.0;
    }
    let clamped_vol = (volume * entry_volume).clamp(0.0, 1.0);
    (clamped_vol * cat_scale * master).clamp(0.0, 1.0)
}

/// Computes full 1.8.9 spatialization parameters (stereo gain, clamped pitch, distance, rolloff, pan).
pub fn compute_spatial_params(
    listener: &ListenerPose,
    req: &SoundRequest,
    category_volumes: &[f32; SoundCategory::COUNT],
) -> SpatialParams {
    let pitch = clamp_pitch(req.pitch);
    let rolloff = rolloff_distance(req.volume);
    let base_gain = normalized_volume(req.volume, 1.0, req.category, category_volumes);

    let Some(sound_pos) = req.pos else {
        return SpatialParams {
            left_gain: base_gain,
            right_gain: base_gain,
            pitch,
            distance: 0.0,
            rolloff,
            attenuation: 1.0,
            pan: 0.0,
        };
    };

    let dx = sound_pos[0] - listener.pos[0];
    let dy = sound_pos[1] - listener.pos[1];
    let dz = sound_pos[2] - listener.pos[2];
    let distance = (dx * dx + dy * dy + dz * dz).sqrt();
    let attenuation = linear_attenuation(distance, req.volume);

    if base_gain <= 0.0 || attenuation <= 0.0 {
        return SpatialParams {
            left_gain: 0.0,
            right_gain: 0.0,
            pitch,
            distance,
            rolloff,
            attenuation,
            pan: 0.0,
        };
    }

    // At the listener's own coordinates (distance < 1e-4), match OpenAL/vanilla by
    // delivering full unattenuated stereo gain (1.0, 1.0) without the -3 dB center-pan drop.
    if distance < 1e-4 {
        return SpatialParams {
            left_gain: base_gain,
            right_gain: base_gain,
            pitch,
            distance,
            rolloff,
            attenuation: 1.0,
            pan: 0.0,
        };
    }

    let right = listener.right_vec();
    let inv_dist = 1.0 / distance;
    let raw_pan = ((dx * right[0] + dy * right[1] + dz * right[2]) * inv_dist).clamp(-1.0, 1.0);

    // Smooth near-field blend within `< 0.5` blocks into constant-power stereo panning
    // driven by dot(dir, listener.right_vec()):
    // pan = -1 => (1, 0), pan = 0 => (sqrt(0.5), sqrt(0.5)), pan = +1 => (0, 1).
    let total_gain = base_gain * attenuation;
    let (left_gain, right_gain, pan) = blend_near_field_pan(distance, total_gain, raw_pan);

    SpatialParams {
        left_gain,
        right_gain,
        pitch,
        distance,
        rolloff,
        attenuation,
        pan,
    }
}

/// Computes stereo `(left_gain, right_gain)` for a voice from a precomputed listener right vector,
/// optional relative 3D offset `[dx, dy, dz]`, linear `rolloff` distance, and `effective_gain`
/// (`base_volume * category_volume * master_volume`).
///
/// Used for dynamic 3D voice re-spatialization and live category volume updates in the mixer.
pub fn compute_relative_stereo_gain(
    listener_right: [f32; 3],
    rel_pos: Option<[f32; 3]>,
    rolloff: f32,
    effective_gain: f32,
) -> (f32, f32) {
    if !effective_gain.is_finite() || effective_gain <= 0.0 {
        return (0.0, 0.0);
    }
    let Some([dx, dy, dz]) = rel_pos else {
        return (effective_gain, effective_gain);
    };
    let distance = (dx * dx + dy * dy + dz * dz).sqrt();
    if !distance.is_finite() || !rolloff.is_finite() || rolloff <= 0.0 || distance >= rolloff {
        return (0.0, 0.0);
    }
    if distance < 1e-4 {
        return (effective_gain, effective_gain);
    }
    let attenuation = (1.0 - distance / rolloff).clamp(0.0, 1.0);
    if attenuation <= 0.0 {
        return (0.0, 0.0);
    }
    let inv_dist = 1.0 / distance;
    let raw_pan =
        ((dx * listener_right[0] + dy * listener_right[1] + dz * listener_right[2]) * inv_dist)
            .clamp(-1.0, 1.0);
    let total_gain = effective_gain * attenuation;
    let (left_gain, right_gain, _) = blend_near_field_pan(distance, total_gain, raw_pan);
    (left_gain, right_gain)
}

/// Computes left and right stereo gains for a [`SoundRequest`] relative to a [`ListenerPose`].
///
/// Implements vanilla 1.8.9 `SoundManager` math:
/// - Linear rolloff distance: `max(16.0, volume * 16.0)` when `volume > 1.0`, else `16.0`.
/// - Normalized gain: `clamp(volume, 0.0, 1.0) * category_volume * master_volume`.
/// - Non-positional sounds (`req.pos == None`) receive equal `(gain, gain)`.
/// - Positional sounds use equal-power left/right panning from the dot product of the
///   unit source direction and the listener's right vector (`look × up`).
pub(crate) fn compute_stereo_gain(
    listener: &ListenerPose,
    req: &SoundRequest,
    category_volumes: &[f32; SoundCategory::COUNT],
) -> (f32, f32) {
    let params = compute_spatial_params(listener, req, category_volumes);
    (params.left_gain, params.right_gain)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sound_category_mapping_matches_vanilla() {
        assert_eq!(SoundCategory::ALL.len(), 9);
        for (i, &cat) in SoundCategory::ALL.iter().enumerate() {
            assert_eq!(cat.index(), i);
            assert_eq!(SoundCategory::from_id(i as u8), Some(cat));
            assert_eq!(SoundCategory::from_name(cat.as_str()), Some(cat));
        }
        assert_eq!(SoundCategory::from_name("hostile"), Some(SoundCategory::Mobs));
        assert_eq!(SoundCategory::from_name("neutral"), Some(SoundCategory::Animals));
        assert_eq!(SoundCategory::from_name("record"), Some(SoundCategory::Records));
        assert_eq!(SoundCategory::from_name("unknown"), None);
    }

    #[test]
    fn rolloff_and_16_block_linear_attenuation() {
        assert_eq!(rolloff_distance(1.0), 16.0);
        assert_eq!(rolloff_distance(0.5), 16.0);
        assert_eq!(rolloff_distance(2.0), 32.0);
        assert_eq!(rolloff_distance(4.0), 64.0);

        assert!((linear_attenuation(0.0, 1.0) - 1.0).abs() < 1e-6);
        assert!((linear_attenuation(4.0, 1.0) - 0.75).abs() < 1e-6);
        assert!((linear_attenuation(8.0, 1.0) - 0.5).abs() < 1e-6);
        assert!((linear_attenuation(12.0, 1.0) - 0.25).abs() < 1e-6);
        assert_eq!(linear_attenuation(16.0, 1.0), 0.0);
        assert_eq!(linear_attenuation(25.0, 1.0), 0.0);

        // Volume > 1.0 extends rolloff distance linearly to 16 * volume.
        assert!((linear_attenuation(16.0, 2.0) - 0.5).abs() < 1e-6);
        assert_eq!(linear_attenuation(32.0, 2.0), 0.0);
    }

    #[test]
    fn pitch_clamping_matches_vanilla_bounds() {
        assert_eq!(clamp_pitch(0.1), 0.5);
        assert_eq!(clamp_pitch(0.5), 0.5);
        assert_eq!(clamp_pitch(1.25), 1.25);
        assert_eq!(clamp_pitch(2.0), 2.0);
        assert_eq!(clamp_pitch(5.0), 2.0);
        assert_eq!(normalized_pitch(0.8, 0.5), 0.5);
        assert_eq!(normalized_pitch(1.5, 2.0), 2.0);
    }

    #[test]
    fn stereo_panning_left_right_and_center() {
        let vols = default_category_volumes();

        // Facing South (+Z, yaw=0): West (-X) is RIGHT, East (+X) is LEFT.
        let listener = ListenerPose::new([0.0, 0.0, 0.0], 0.0, 0.0);
        let right = listener.right_vec();
        assert!((right[0] - (-1.0)).abs() < 1e-5);
        assert!(right[1].abs() < 1e-5);
        assert!(right[2].abs() < 1e-5);

        // Sound 8 blocks to the right (-X): attenuation = 0.5, pan = +1.0 => (0.0, 0.5).
        let req_right = SoundRequest::positional("dig.stone", [-8.0, 0.0, 0.0], 1.0, 1.0, SoundCategory::Blocks);
        let (l, r) = compute_stereo_gain(&listener, &req_right, &vols);
        assert!(l.abs() < 1e-5, "expected ~0 left gain, got {l}");
        assert!((r - 0.5).abs() < 1e-5, "expected ~0.5 right gain, got {r}");

        // Sound 8 blocks to the left (+X): attenuation = 0.5, pan = -1.0 => (0.5, 0.0).
        let req_left = SoundRequest::positional("dig.stone", [8.0, 0.0, 0.0], 1.0, 1.0, SoundCategory::Blocks);
        let (l, r) = compute_stereo_gain(&listener, &req_left, &vols);
        assert!((l - 0.5).abs() < 1e-5, "expected ~0.5 left gain, got {l}");
        assert!(r.abs() < 1e-5, "expected ~0 right gain, got {r}");

        // Sound 8 blocks directly ahead (+Z): attenuation = 0.5, pan = 0.0 => equal stereo power.
        let req_front = SoundRequest::positional("dig.stone", [0.0, 0.0, 8.0], 1.0, 1.0, SoundCategory::Blocks);
        let (l, r) = compute_stereo_gain(&listener, &req_front, &vols);
        let expected = 0.5 * std::f32::consts::FRAC_1_SQRT_2;
        assert!((l - expected).abs() < 1e-5);
        assert!((r - expected).abs() < 1e-5);
        assert!(((l * l + r * r).sqrt() - 0.5).abs() < 1e-5);

        // Sound beyond 16 blocks: completely attenuated.
        let req_far = SoundRequest::positional("dig.stone", [-16.0, 0.0, 0.0], 1.0, 1.0, SoundCategory::Blocks);
        assert_eq!(compute_stereo_gain(&listener, &req_far, &vols), (0.0, 0.0));
    }

    #[test]
    fn facing_north_swaps_east_west_panning() {
        let vols = default_category_volumes();
        // Facing North (-Z, yaw=180): East (+X) is RIGHT, West (-X) is LEFT.
        let listener = ListenerPose::new([10.0, 64.0, 20.0], 180.0, -30.0);
        let req_east = SoundRequest::positional("mob.zombie.say", [14.0, 64.0, 20.0], 1.0, 1.0, SoundCategory::Mobs);
        let (l, r) = compute_stereo_gain(&listener, &req_east, &vols);
        assert!(l.abs() < 1e-5);
        assert!((r - 0.75).abs() < 1e-5);
    }

    #[test]
    fn category_and_master_volume_scaling() {
        let mut vols = default_category_volumes();
        vols[SoundCategory::Master.index()] = 0.5;
        vols[SoundCategory::Blocks.index()] = 0.4;

        let listener = ListenerPose::default();

        // Non-positional Blocks sound: 1.0 * 0.4 * 0.5 = 0.2 per channel.
        let req_blocks = SoundRequest::non_positional("gui.button.press", 1.0, 1.0, SoundCategory::Blocks);
        let (l, r) = compute_stereo_gain(&listener, &req_blocks, &vols);
        assert!((l - 0.2).abs() < 1e-6);
        assert!((r - 0.2).abs() < 1e-6);

        // Master category applies master slider once (0.5, not 0.25).
        let req_master = SoundRequest::non_positional("gui.button.press", 1.0, 1.0, SoundCategory::Master);
        let (l, r) = compute_stereo_gain(&listener, &req_master, &vols);
        assert!((l - 0.5).abs() < 1e-6);
        assert!((r - 0.5).abs() < 1e-6);

        // Volume > 1.0 clamps gain to 1.0 while extending rolloff distance.
        let req_loud = SoundRequest::positional("random.explode", [-16.0, 0.0, 0.0], 4.0, 1.0, SoundCategory::Blocks);
        // distance = 16, rolloff = 64 => attenuation = 0.75; base_gain = 1.0 * 0.4 * 0.5 = 0.2; total = 0.15 right.
        let (l, r) = compute_stereo_gain(&listener, &req_loud, &vols);
        assert!(l.abs() < 1e-5);
        assert!((r - 0.15).abs() < 1e-5);
    }

    #[test]
    fn zero_distance_returns_full_stereo_gain_without_center_drop() {
        let vols = default_category_volumes();
        let listener = ListenerPose::new([10.0, 64.0, -5.0], 45.0, -15.0);

        // Exact player coordinates (distance == 0): full (1.0, 1.0), not (0.7071, 0.7071).
        let req_exact = SoundRequest::positional(
            "game.player.hurt",
            [10.0, 64.0, -5.0],
            1.0,
            1.0,
            SoundCategory::Players,
        );
        let (l, r) = compute_stereo_gain(&listener, &req_exact, &vols);
        assert!((l - 1.0).abs() < 1e-6, "expected 1.0 left gain, got {l}");
        assert!((r - 1.0).abs() < 1e-6, "expected 1.0 right gain, got {r}");

        // Sub-epsilon offset (distance < 1e-4): still full (1.0, 1.0).
        let req_near = SoundRequest::positional(
            "game.player.hurt",
            [10.00005, 64.0, -5.0],
            1.0,
            1.0,
            SoundCategory::Players,
        );
        let (l2, r2) = compute_stereo_gain(&listener, &req_near, &vols);
        assert!((l2 - 1.0).abs() < 1e-6, "expected 1.0 left gain, got {l2}");
        assert!((r2 - 1.0).abs() < 1e-6, "expected 1.0 right gain, got {r2}");

        // Also check compute_relative_stereo_gain at distance < 1e-4.
        let (rl, rr) =
            compute_relative_stereo_gain(listener.right_vec(), Some([0.0, 0.0, 0.0]), 16.0, 0.6);
        assert!((rl - 0.6).abs() < 1e-6);
        assert!((rr - 0.6).abs() < 1e-6);
    }

    #[test]
    fn near_field_center_pan_transition_is_continuous_without_3db_jump() {
        let vols = default_category_volumes();
        let listener = ListenerPose::new([0.0, 64.0, 0.0], 0.0, 0.0);

        // Straight ahead (+Z) across 1e-4 and 0.5 blocks must transition smoothly without a +3 dB jump.
        let distances = [0.0f32, 0.00005, 0.0001, 0.0002, 0.05, 0.15, 0.25, 0.35, 0.5, 0.51];
        let mut prev_l: Option<f32> = None;
        for &d in &distances {
            let req = SoundRequest::positional(
                "dig.stone",
                [0.0, 64.0, d],
                1.0,
                1.0,
                SoundCategory::Blocks,
            );
            let (l, r) = compute_stereo_gain(&listener, &req, &vols);
            assert!((l - r).abs() < 1e-6, "center sound at d={d} should stay balanced: L={l}, R={r}");
            let (rl, rr) = compute_relative_stereo_gain(
                listener.right_vec(),
                Some([0.0, 0.0, d]),
                16.0,
                1.0,
            );
            assert!((l - rl).abs() < 1e-6 && (r - rr).abs() < 1e-6);
            if let Some(pl) = prev_l {
                assert!(
                    l <= pl + 1e-5,
                    "center gain must decrease monotonically at d={d}: prev={pl}, cur={l}"
                );
            }
            prev_l = Some(l);
        }

        // Specifically verify there is no jump across the 1e-4 threshold!
        let req_below =
            SoundRequest::positional("dig.stone", [0.0, 64.0, 0.00009], 1.0, 1.0, SoundCategory::Blocks);
        let req_above =
            SoundRequest::positional("dig.stone", [0.0, 64.0, 0.00011], 1.0, 1.0, SoundCategory::Blocks);
        let (lb, rb) = compute_stereo_gain(&listener, &req_below, &vols);
        let (la, ra) = compute_stereo_gain(&listener, &req_above, &vols);
        assert!((lb - la).abs() < 1e-4, "discontinuity across 1e-4: {lb} -> {la}");
        assert!((rb - ra).abs() < 1e-4, "discontinuity across 1e-4: {rb} -> {ra}");

        // At d = 0.5 blocks straight ahead, reaches exact constant-power center gain.
        let req_edge =
            SoundRequest::positional("dig.stone", [0.0, 64.0, 0.5], 1.0, 1.0, SoundCategory::Blocks);
        let (le, re) = compute_stereo_gain(&listener, &req_edge, &vols);
        let expected_edge = (1.0 - 0.5 / 16.0) * std::f32::consts::FRAC_1_SQRT_2;
        assert!((le - expected_edge).abs() < 1e-5);
        assert!((re - expected_edge).abs() < 1e-5);
    }

    #[test]
    fn thunder_scales_attenuation_radius_before_clamping_gain_and_aliases_match() {
        assert_eq!(SoundCategory::Hostile, SoundCategory::Mobs);
        assert_eq!(SoundCategory::Neutral, SoundCategory::Animals);
        assert_eq!(rolloff_distance(10_000.0), 160_000.0);
        assert_eq!(rolloff_distance(f32::NAN), 16.0);
        assert_eq!(rolloff_distance(f32::INFINITY), 16.0);
        assert!(rolloff_distance(f32::MAX).is_finite());

        let mut vols = default_category_volumes();
        vols[SoundCategory::Master.index()] = 0.8;
        vols[SoundCategory::Weather.index()] = 0.5;
        let listener = ListenerPose::new([0.0, 64.0, 0.0], 0.0, 0.0);

        // Distant thunder at 800 blocks with volume 10_000.0:
        // rolloff = 160_000 blocks => attenuation = 1 - 800/160_000 = 0.995;
        // gain is clamped to 1.0 * 0.5 * 0.8 = 0.40 before attenuation!
        let thunder = SoundRequest::positional(
            "ambient.weather.thunder",
            [-800.0, 64.0, 0.0],
            10_000.0,
            0.9,
            SoundCategory::Weather,
        );
        let sp = compute_spatial_params(&listener, &thunder, &vols);
        assert_eq!(sp.rolloff, 160_000.0);
        assert!((sp.attenuation - 0.995).abs() < 1e-5);
        assert!(sp.left_gain.abs() < 1e-5);
        assert!((sp.right_gain - (0.40 * 0.995)).abs() < 1e-5);

        // Non-finite volume is safely muted.
        assert_eq!(normalized_volume(f32::INFINITY, 1.0, SoundCategory::Weather, &vols), 0.0);
        assert_eq!(normalized_volume(f32::NAN, 1.0, SoundCategory::Weather, &vols), 0.0);
    }
}
