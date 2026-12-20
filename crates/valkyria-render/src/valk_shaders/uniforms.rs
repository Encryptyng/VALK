//! Frame uniform buffer packing, celestial orbit math, texel-snapped cached shadow
//! projection, Halton TAA jitter, and artistic Overworld / Nether / End palettes for
//! the Native Valk Next-Gen Vulkan Shaderpack.

use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3, Vec4};

use super::ValkNativeConfig;
use crate::shaderpack::vk_pipeline::ShaderFrameState;

/// Feature flag bitmask packed in `ValkFrameUniforms::flags0[2]`.
pub(super) const FEAT_WAVING_FOLIAGE: u32 = 1 << 0;
pub(super) const FEAT_GLOWING_ORES: u32 = 1 << 1;
pub(super) const FEAT_RAIN_PUDDLES: u32 = 1 << 2;
pub(super) const FEAT_GTAO: u32 = 1 << 3;
pub(super) const FEAT_VOLUMETRIC_LIGHT: u32 = 1 << 4;
pub(super) const FEAT_WATER_CAUSTICS: u32 = 1 << 5;
pub(super) const FEAT_BLOOM: u32 = 1 << 6;
pub(super) const FEAT_TAA: u32 = 1 << 7;

/// Unified 16-byte-aligned std140 UBO shared by all Native Valk Vulkan passes (672 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(super) struct ValkFrameUniforms {
    pub view_proj: [[f32; 4]; 4],
    pub unjittered_vp: [[f32; 4]; 4],
    pub inv_view_proj: [[f32; 4]; 4],
    pub inv_unjittered_vp: [[f32; 4]; 4],
    pub prev_view_proj: [[f32; 4]; 4],
    pub shadow_vp: [[f32; 4]; 4],
    /// xyz = world camera pos, w = frameTimeCounter (seconds)
    pub camera_pos: [f32; 4],
    /// xyz = previous frame camera pos, w = frameTime (seconds)
    pub prev_camera_pos: [f32; 4],
    /// xyz = world sun unit dir, w = sun elevation `sun_dir.y`
    pub sun_dir: [f32; 4],
    /// xyz = world moon unit dir, w = day_factor (`0.0` night .. `1.0` full day)
    pub moon_dir: [f32; 4],
    /// xyz = active shadow light unit dir, w = sunset_factor (`0.0` .. `1.0`)
    pub shadow_dir: [f32; 4],
    /// rgb = linear direct sun/moon radiance, w = rain_strength (`0..1`)
    pub sun_color: [f32; 4],
    /// rgb = linear sky zenith color, w = wetness (`0..1`)
    pub sky_zenith: [f32; 4],
    /// rgb = linear sky horizon color, w = exposure multiplier
    pub sky_horizon: [f32; 4],
    /// rgb = linear hemisphere ambient fill, w = night_vision (`0..1`)
    pub ambient_color: [f32; 4],
    /// rgb = linear distance fog color, w = fog_density
    pub fog_color: [f32; 4],
    /// `[width, height, 1/width, 1/height]`
    pub screen_params: [f32; 4],
    /// `[half_w, half_h, 1/half_w, 1/half_h]`
    pub half_params: [f32; 4],
    /// `[near, far, fog_start, fog_end]`
    pub clip_fog: [f32; 4],
    /// `[shadow_res, 1/shadow_res, shadow_dist, shadow_samples]`
    pub shadow_params: [f32; 4],
    /// `[jitter_ndc_x, jitter_ndc_y, partial_ticks, torch_flicker]`
    pub jitter_anim: [f32; 4],
    /// `[frame_index, dimension_u32 (0=OW,1=Nether,2=End), feature_bits, quality_bits | (min_section_y_i8 << 16)]`
    pub flags0: [u32; 4],
    /// `[is_eye_in_water, has_dyn_shadow, taa_history_valid, vol_history_valid]`
    pub flags1: [u32; 4],
    /// `rgba` per-draw hurt/flash overlay tint (`a == 0` for normal geometry).
    pub entity_tint: [f32; 4],
}

const _: () = assert!(std::mem::size_of::<ValkFrameUniforms>() == 672);

/// 8-sample Halton(2, 3) sub-pixel TAA jitter sequence centered in `[-0.5, +0.5]`.
const HALTON_8: [[f32; 2]; 8] = [
    [0.500000 - 0.5, 0.333333 - 0.5],
    [0.250000 - 0.5, 0.666667 - 0.5],
    [0.750000 - 0.5, 0.111111 - 0.5],
    [0.125000 - 0.5, 0.444444 - 0.5],
    [0.625000 - 0.5, 0.777778 - 0.5],
    [0.375000 - 0.5, 0.222222 - 0.5],
    [0.875000 - 0.5, 0.555556 - 0.5],
    [0.062500 - 0.5, 0.888889 - 0.5],
];

/// Persistent temporal & shadow-cache state tracked across frames inside `VkValkShaderRuntime`.
pub(super) struct ValkTemporalState {
    pub frame_index: u32,
    pub prev_unjittered_vp: Mat4,
    pub prev_cam_pos: Vec3,
    pub prev_sun_dir: Vec3,
    pub prev_rain: f32,
    pub prev_dim: i8,
    pub prev_min_section_y: i32,
    pub taa_history_valid: bool,
    pub vol_history_valid: bool,
    pub static_shadow_valid: bool,
    pub last_shadow_chunks_version: u64,
    pub last_shadow_dir: Vec3,
    pub last_shadow_anchor: Vec3,
    pub cached_shadow_vp: Mat4,
}

impl Default for ValkTemporalState {
    fn default() -> Self {
        Self {
            frame_index: 0,
            prev_unjittered_vp: Mat4::IDENTITY,
            prev_cam_pos: Vec3::ZERO,
            prev_sun_dir: Vec3::new(0.0, 1.0, 0.0),
            prev_rain: 0.0,
            prev_dim: 0,
            prev_min_section_y: 0,
            taa_history_valid: false,
            vol_history_valid: false,
            static_shadow_valid: false,
            last_shadow_chunks_version: u64::MAX,
            last_shadow_dir: Vec3::new(0.0, 1.0, 0.0),
            last_shadow_anchor: Vec3::new(1e9, 1e9, 1e9),
            cached_shadow_vp: Mat4::IDENTITY,
        }
    }
}

impl ValkTemporalState {
    pub fn invalidate_history(&mut self) {
        self.taa_history_valid = false;
        self.vol_history_valid = false;
    }

    pub fn invalidate_shadows(&mut self) {
        self.static_shadow_valid = false;
    }
}

/// Output of `build_valk_frame_uniforms`: ready-to-upload UBO + whether static shadows need re-render.
pub(super) struct BuiltValkFrame {
    pub ubo: ValkFrameUniforms,
    pub render_static_shadow: bool,
    pub hiz_vp: [[f32; 4]; 4],
}

/// Computes `sun_world`, `moon_world`, and active `shadow_light_world` matching `GpuState`'s
/// shadow culling math (`sun_path_rotation = -32°` for scenic angled sunlight even at noon).
pub(super) const VALK_SUN_PATH_ROTATION_DEG: f32 = -32.0;

#[inline]
pub(super) fn compute_celestial_dirs(sun_angle: f32) -> (Vec3, Vec3, Vec3) {
    let sun_rad = sun_angle * std::f32::consts::TAU;
    let path_rot = VALK_SUN_PATH_ROTATION_DEG.to_radians();
    let raw_x = sun_rad.cos();
    let raw_y = sun_rad.sin();
    let sun_world = Vec3::new(raw_x, raw_y * path_rot.cos(), -raw_y * path_rot.sin())
        .normalize_or_zero();
    let moon_world = -sun_world;
    let shadow_light_world = if sun_world.y >= -0.05 {
        sun_world
    } else {
        moon_world
    };
    // Prevent grazing horizon shadow frustums that stretch texels to infinity
    let clamped_shadow = if shadow_light_world.y < 0.14 {
        Vec3::new(shadow_light_world.x, 0.14, shadow_light_world.z).normalize_or_zero()
    } else {
        shadow_light_world
    };
    (sun_world, moon_world, clamped_shadow)
}

#[inline]
fn lerp_vec3(a: Vec3, b: Vec3, t: f32) -> Vec3 {
    a + (b - a) * t.clamp(0.0, 1.0)
}

#[inline]
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Builds a texel-snapped right-handed `[0, 1]` orthographic shadow matrix centered on `anchor`.
fn build_snapped_shadow_vp(anchor: Vec3, light_dir: Vec3, shadow_dist: f32, shadow_res: u32) -> Mat4 {
    let up = if light_dir.y.abs() > 0.96 {
        Vec3::Z
    } else {
        Vec3::Y
    };
    let eye = anchor + light_dir * (shadow_dist * 1.15);
    let view = Mat4::look_at_rh(eye, anchor, up);
    let proj = Mat4::orthographic_rh(
        -shadow_dist,
        shadow_dist,
        -shadow_dist,
        shadow_dist,
        0.0,
        shadow_dist * 2.4,
    );
    let mut vp = proj * view;

    // Texel-grid snap to completely eliminate shadow edge shimmer while walking!
    let half_res = (shadow_res.max(64) as f32) * 0.5;
    let origin_clip = vp * Vec4::new(0.0, 0.0, 0.0, 1.0);
    let tx = origin_clip.x * half_res;
    let ty = origin_clip.y * half_res;
    let dx = (tx.round() - tx) / half_res;
    let dy = (ty.round() - ty) / half_res;
    vp.w_axis.x += dx;
    vp.w_axis.y += dy;
    vp
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_valk_frame_uniforms(
    temporal: &mut ValkTemporalState,
    cfg: &ValkNativeConfig,
    dimension: i8,
    st: &ShaderFrameState,
    min_section_y: i32,
    width: u32,
    height: u32,
    chunks_version: u64,
    has_dyn_shadow: bool,
) -> BuiltValkFrame {
    let w_f = width.max(1) as f32;
    let h_f = height.max(1) as f32;
    let hw_f = ((width.max(1) + 1) / 2).max(1) as f32;
    let hh_f = ((height.max(1) + 1) / 2).max(1) as f32;
    let aspect = (w_f / h_f).max(0.1);
    let near = st.near.max(0.05);
    let far = st.far.max(256.0);

    let cam_pos = Vec3::from(st.camera_pos);
    let forward = Vec3::new(
        st.camera_yaw_rad.cos() * st.camera_pitch_rad.cos(),
        st.camera_pitch_rad.sin(),
        st.camera_yaw_rad.sin() * st.camera_pitch_rad.cos(),
    )
    .normalize_or_zero();
    let view_rot = st.view_fx * Mat4::look_to_rh(Vec3::ZERO, forward, Vec3::Y);
    let view = view_rot * Mat4::from_translation(-cam_pos);
    let proj_unjittered = Mat4::perspective_rh(st.fov_deg.clamp(10.0, 150.0).to_radians(), aspect, near, far);
    let unjittered_vp = proj_unjittered * view;
    let inv_unjittered_vp = unjittered_vp.inverse();

    // Halton(2, 3) sub-pixel TAA jitter in NDC (zeroed when TAA disabled)
    let jitter_ndc = if cfg.taa_enabled {
        let h = HALTON_8[(temporal.frame_index & 7) as usize];
        [h[0] * (2.0 / w_f), h[1] * (2.0 / h_f)]
    } else {
        [0.0, 0.0]
    };
    let mut proj_jittered = proj_unjittered;
    proj_jittered.z_axis.x += jitter_ndc[0];
    proj_jittered.z_axis.y += jitter_ndc[1];
    let view_proj = proj_jittered * view;
    let inv_view_proj = view_proj.inverse();

    let (sun_dir, moon_dir, shadow_dir) = compute_celestial_dirs(st.sun_angle);
    let rain = st.rain_strength.clamp(0.0, 1.0);
    let wetness = st.wetness.clamp(0.0, 1.0).max(rain);

    // Invalidate TAA/volumetric history on teleport, abrupt time/weather jump, or dimension switch
    // so stale sky/cloud frames can NEVER ghost into a new scenario!
    let teleported = (cam_pos - temporal.prev_cam_pos).length_squared() > 256.0;
    let env_jumped = sun_dir.dot(temporal.prev_sun_dir) < 0.995
        || (rain - temporal.prev_rain).abs() > 0.10
        || dimension != temporal.prev_dim
        || min_section_y != temporal.prev_min_section_y;
    if teleported || env_jumped {
        temporal.taa_history_valid = false;
        temporal.vol_history_valid = false;
    }
    if min_section_y != temporal.prev_min_section_y {
        temporal.static_shadow_valid = false;
    }
    temporal.prev_sun_dir = sun_dir;
    temporal.prev_rain = rain;
    temporal.prev_dim = dimension;
    temporal.prev_min_section_y = min_section_y;

    // Split Cached Shadow Decision: re-rasterize static terrain shadow ONLY on chunk edits,
    // sun movement (> ~0.25°), camera drift (> 8 blocks from snapped anchor), or first frame!
    let sdist = cfg.shadow_distance.clamp(48.0, 224.0);
    let sres = cfg.shadow_resolution.clamp(512, 4096);
    let snapped_anchor = (cam_pos / 8.0).floor() * 8.0;
    let cam_drift = (cam_pos - temporal.last_shadow_anchor).abs();
    let sun_dot = shadow_dir.dot(temporal.last_shadow_dir);
    let need_static_shadow = dimension == 0
        && (!temporal.static_shadow_valid
            || temporal.last_shadow_chunks_version != chunks_version
            || sun_dot < 0.999990
            || cam_drift.x > 8.0
            || cam_drift.y > 8.0
            || cam_drift.z > 8.0);
    if need_static_shadow {
        temporal.cached_shadow_vp = build_snapped_shadow_vp(snapped_anchor, shadow_dir, sdist, sres);
        temporal.last_shadow_chunks_version = chunks_version;
        temporal.last_shadow_dir = shadow_dir;
        temporal.last_shadow_anchor = snapped_anchor;
        temporal.static_shadow_valid = true;
    }

    // Artistic Clean-Room Reimagined Lighting & Atmosphere Palettes (linear radiance!)
    let sun_elev = sun_dir.y;
    let day_factor = smoothstep(-0.08, 0.22, sun_elev);
    let sunset_factor = (smoothstep(-0.14, 0.04, sun_elev) * (1.0 - smoothstep(0.06, 0.34, sun_elev)))
        * (1.0 - rain * 0.75);
    let night_factor = 1.0 - day_factor;

    let (sun_col, zenith_col, horizon_col, ambient_col, fog_col, dim_u32) = match dimension {
        // The menu can request a clear black night without changing the saved pack preset.
        0 if st.menu_moon.is_some() => (
            Vec3::new(0.085, 0.115, 0.19),
            Vec3::new(0.00005, 0.0001, 0.0004),
            Vec3::new(0.0009, 0.0016, 0.004),
            Vec3::new(0.016, 0.024, 0.045),
            Vec3::new(0.003, 0.005, 0.013),
            0u32,
        ),
        // Nether: fiery crimson-amber volcanic gloom with warm lava bounce
        -1 => (
            Vec3::new(0.45, 0.14, 0.06),
            Vec3::new(0.18, 0.032, 0.020),
            Vec3::new(0.42, 0.11, 0.045),
            Vec3::new(0.28, 0.10, 0.075),
            Vec3::new(0.30, 0.075, 0.038),
            1u32,
        ),
        // The End: deep cosmic obsidian-indigo void with subtle violet nebula accents
        1 => (
            Vec3::new(0.42, 0.34, 0.72),
            Vec3::new(0.008, 0.005, 0.022),
            Vec3::new(0.042, 0.024, 0.095),
            Vec3::new(0.11, 0.088, 0.19),
            Vec3::new(0.026, 0.015, 0.058),
            2u32,
        ),
        // Overworld: warm golden sunlight, crisp azure sky shadows, rich fiery sunsets, starry nights!
        _ => {
            // Noon direct sunlight (warm golden, crisp highlight headroom on sand!), fiery amber sunset, silvery moon
            let day_sun = Vec3::new(2.05, 1.80, 1.44);
            let sunset_sun = Vec3::new(2.65, 1.02, 0.34);
            let moon_col = Vec3::new(0.14, 0.21, 0.38);
            let mut direct = lerp_vec3(moon_col, day_sun, day_factor);
            direct = lerp_vec3(direct, sunset_sun, sunset_factor * 0.90);
            // Rain softens direct sunlight into cool overcast glow
            let rain_sun = Vec3::new(0.45, 0.52, 0.62) * (0.25 + 0.75 * day_factor);
            direct = lerp_vec3(direct, rain_sun, rain * 0.85);

            // Sky zenith & horizon (linear HDR colors for rich Reimagined sky gradient)
            let zenith_day = Vec3::new(0.075, 0.27, 0.76);
            let zenith_sunset = Vec3::new(0.075, 0.085, 0.28);
            let zenith_night = Vec3::new(0.004, 0.009, 0.030);
            let mut zenith = lerp_vec3(zenith_night, zenith_day, day_factor);
            zenith = lerp_vec3(zenith, zenith_sunset, sunset_factor * 0.82);
            let zenith_rain = Vec3::new(0.12, 0.15, 0.20) * (0.18 + 0.82 * day_factor);
            zenith = lerp_vec3(zenith, zenith_rain, rain * 0.88);

            let horizon_day = Vec3::new(0.46, 0.70, 0.96);
            let horizon_sunset = Vec3::new(1.45, 0.44, 0.14);
            let horizon_night = Vec3::new(0.014, 0.028, 0.065);
            let mut horizon = lerp_vec3(horizon_night, horizon_day, day_factor);
            horizon = lerp_vec3(horizon, horizon_sunset, sunset_factor * 0.94);
            let horizon_rain = Vec3::new(0.24, 0.28, 0.34) * (0.20 + 0.80 * day_factor);
            horizon = lerp_vec3(horizon, horizon_rain, rain * 0.88);

            // Crisp cool-azure sky hemisphere shadow fill (warm sun vs cool shadow contrast!)
            let amb_day = Vec3::new(0.21, 0.34, 0.55);
            let amb_sunset = Vec3::new(0.28, 0.19, 0.28);
            let amb_night = Vec3::new(0.018, 0.032, 0.068);
            let mut ambient = lerp_vec3(amb_night, amb_day, day_factor);
            ambient = lerp_vec3(ambient, amb_sunset, sunset_factor * 0.70);
            let amb_rain = Vec3::new(0.17, 0.20, 0.25) * (0.22 + 0.78 * day_factor);
            ambient = lerp_vec3(ambient, amb_rain, rain * 0.76);

            let fog = lerp_vec3(horizon, zenith, 0.14 + 0.12 * night_factor);
            (direct, zenith, horizon, ambient, fog, 0u32)
        }
    };

    let t = st.frame_time_counter;
    let torch_flicker = 0.965 + 0.035 * ((t * 7.3).sin() * 0.6 + (t * 13.7).sin() * 0.4);

    let mut feat_bits = 0u32;
    if cfg.waving_foliage {
        feat_bits |= FEAT_WAVING_FOLIAGE;
    }
    if cfg.glowing_ores {
        feat_bits |= FEAT_GLOWING_ORES;
    }
    if cfg.rain_puddles {
        feat_bits |= FEAT_RAIN_PUDDLES;
    }
    if cfg.gtao_enabled {
        feat_bits |= FEAT_GTAO;
    }
    if cfg.volumetric_light {
        feat_bits |= FEAT_VOLUMETRIC_LIGHT;
    }
    if cfg.water_caustics {
        feat_bits |= FEAT_WATER_CAUSTICS;
    }
    if cfg.bloom_enabled {
        feat_bits |= FEAT_BLOOM;
    }
    if cfg.taa_enabled {
        feat_bits |= FEAT_TAA;
    }

    let min_sy_packed = ((min_section_y.clamp(-128, 127) as i8 as u8) as u32) << 16;
    let clouds = if st.menu_moon.is_some() { 0 } else { cfg.cloud_style as u32 & 3 };
    let quality_bits = clouds
        | (((cfg.cloud_quality as u32).clamp(1, 3) & 3) << 2)
        | (((cfg.water_reflection as u32).min(2) & 3) << 4)
        | (((st.moon_phase as u32) & 7) << 6)
        | ((st.menu_moon.is_some() as u32) << 9)
        | min_sy_packed;

    let prev_vp = if temporal.taa_history_valid || temporal.vol_history_valid {
        temporal.prev_unjittered_vp
    } else {
        unjittered_vp
    };

    // Only the visible moon is art-directed. Preserve the cached shadow projection.
    let moon_dir = st.menu_moon.map_or(moon_dir, |[x, y]| Vec3::new(x, y, -100.).normalize());
    let ubo = ValkFrameUniforms {
        view_proj: view_proj.to_cols_array_2d(),
        unjittered_vp: unjittered_vp.to_cols_array_2d(),
        inv_view_proj: inv_view_proj.to_cols_array_2d(),
        inv_unjittered_vp: inv_unjittered_vp.to_cols_array_2d(),
        prev_view_proj: prev_vp.to_cols_array_2d(),
        shadow_vp: temporal.cached_shadow_vp.to_cols_array_2d(),
        camera_pos: [cam_pos.x, cam_pos.y, cam_pos.z, st.frame_time_counter],
        prev_camera_pos: [
            temporal.prev_cam_pos.x,
            temporal.prev_cam_pos.y,
            temporal.prev_cam_pos.z,
            st.frame_time.clamp(0.0001, 0.25),
        ],
        sun_dir: [sun_dir.x, sun_dir.y, sun_dir.z, sun_elev],
        moon_dir: [moon_dir.x, moon_dir.y, moon_dir.z, day_factor],
        shadow_dir: [shadow_dir.x, shadow_dir.y, shadow_dir.z, sunset_factor],
        sun_color: [sun_col.x, sun_col.y, sun_col.z, rain],
        sky_zenith: [zenith_col.x, zenith_col.y, zenith_col.z, wetness],
        sky_horizon: [horizon_col.x, horizon_col.y, horizon_col.z, cfg.exposure],
        ambient_color: [
            ambient_col.x,
            ambient_col.y,
            ambient_col.z,
            st.night_vision.clamp(0.0, 1.0),
        ],
        fog_color: [fog_col.x, fog_col.y, fog_col.z, st.fog_density.max(0.0)],
        screen_params: [w_f, h_f, 1.0 / w_f, 1.0 / h_f],
        half_params: [hw_f, hh_f, 1.0 / hw_f, 1.0 / hh_f],
        clip_fog: [near, far, st.fog_start.max(8.0), st.fog_end.max(st.fog_start + 16.0)],
        shadow_params: [sres as f32, 1.0 / (sres as f32), sdist, cfg.shadow_samples as f32],
        jitter_anim: [jitter_ndc[0], jitter_ndc[1], st.partial_ticks, torch_flicker],
        flags0: [temporal.frame_index, dim_u32, feat_bits, quality_bits],
        flags1: [
            st.is_eye_in_water.max(0) as u32,
            u32::from(has_dyn_shadow && dimension == 0),
            u32::from(temporal.taa_history_valid && cfg.taa_enabled),
            u32::from(temporal.vol_history_valid),
        ],
        entity_tint: [0.0, 0.0, 0.0, 0.0],
    };

    temporal.prev_unjittered_vp = unjittered_vp;
    temporal.prev_cam_pos = cam_pos;
    temporal.frame_index = temporal.frame_index.wrapping_add(1);

    BuiltValkFrame {
        ubo,
        render_static_shadow: need_static_shadow,
        hiz_vp: unjittered_vp.to_cols_array_2d(),
    }
}
