//! Minecraft 1.8.9 `EntityRenderer` camera effects, dynamic FOV, fog, and F5
//! third-person camera collision.
//!
//! 1-to-1 port of the vanilla 1.8.9 client methods in
//! `net.minecraft.client.renderer.EntityRenderer` and
//! `net.minecraft.client.entity.AbstractClientPlayer`:
//!
//! - [`update_fov_modifier`] (`AbstractClientPlayer.getFovModifier` + `EntityRenderer.updateFovModifierHand`)
//! - [`get_fov_modifier`] (`EntityRenderer.getFOVModifier`)
//! - [`view_bobbing_matrix`] (`EntityRenderer.setupViewBobbing`)
//! - [`hurt_camera_matrix`] (`EntityRenderer.hurtCameraEffect`)
//! - [`compute_fog_189`] (`EntityRenderer.setupFog` + `EntityRenderer.updateFogColor`)
//! - [`orient_camera_third_person`] (`EntityRenderer.orientCamera`)

use glam::{Mat4, Vec3};
use valkyria_world::{BlockShape, ClientWorld, block_props, blocks};

/// Vanilla 1.8.9 maximum third-person camera boom distance (`EntityRenderer.thirdPersonDistance`).
pub const THIRD_PERSON_DISTANCE: f64 = 4.0;

/// Vanilla 1.8.9 half-extent of the 8-corner F5 camera collision box (`0.1F`).
pub const THIRD_PERSON_BOX_OFFSET: f64 = 0.1;

/// Vanilla 1.8.9 underwater fog color (`EntityRenderer.updateFogColor`, no Respiration / Water Breathing).
pub const WATER_FOG_COLOR: [f32; 3] = [0.02, 0.02, 0.2];

/// Vanilla 1.8.9 lava fog color (`EntityRenderer.updateFogColor`).
pub const LAVA_FOG_COLOR: [f32; 3] = [0.6, 0.1, 0.0];

/// Vanilla 1.8.9 blindness fog color (`EntityRenderer.updateFogColor`, duration >= 20 ticks).
pub const BLINDNESS_FOG_COLOR: [f32; 3] = [0.0, 0.0, 0.0];

/// Per-player / renderer camera effect state mirroring the fields read by
/// vanilla 1.8.9 `EntityRenderer`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CameraFxState {
    /// Current `EntityPlayer.distanceWalkedModified`.
    pub distance_walked: f32,
    /// Previous tick `EntityPlayer.prevDistanceWalkedModified`.
    pub prev_distance_walked: f32,
    /// Current `EntityPlayer.cameraYaw` (horizontal walk bob amplitude, clamped to `0.1`).
    pub camera_yaw: f32,
    /// Previous tick `EntityPlayer.prevCameraYaw`.
    pub prev_camera_yaw: f32,
    /// Current `EntityPlayer.cameraPitch` (landing/falling vertical tilt in degrees).
    pub camera_pitch: f32,
    /// Previous tick `EntityPlayer.prevCameraPitch`.
    pub prev_camera_pitch: f32,
    /// Remaining hurt animation ticks (`EntityLivingBase.hurtTime`, typically `10 -> 0`).
    pub hurt_time: f32,
    pub hurt_roll_scale: f32,
    /// Initial hurt animation duration (`EntityLivingBase.maxHurtTime`, typically `10`).
    pub max_hurt_time: f32,
    /// Direction in degrees the player was hit from (`EntityLivingBase.attackedAtYaw`).
    pub attacked_at_yaw: f32,
    /// Current smoothed FOV multiplier (`EntityRenderer.fovModifierHand`, clamped to `0.1..=1.5`).
    pub fov_modifier_hand: f32,
    /// Previous tick smoothed FOV multiplier (`EntityRenderer.fovModifierHandPrev`).
    pub fov_modifier_hand_prev: f32,
    /// Vanilla `GameSettings.thirdPersonView`: `0` = 1st person, `1` = 3rd back, `2` = 3rd front.
    pub third_person_mode: u8,
    /// Vanilla `GameSettings.viewBobbing` toggle.
    pub bob_view: bool,
    /// `true` when player health <= 0.0 (enables vanilla death FOV zoom & camera roll tilt).
    pub is_dead: bool,
    /// Ticks elapsed since player death (`EntityLivingBase.deathTime`, `0..=20`).
    pub death_time: f32,
    /// Current portal / nausea distortion intensity (`EntityPlayerSP.timeInPortal`, `0.0..=1.0`).
    pub time_in_portal: f32,
    /// Previous tick portal / nausea distortion intensity (`EntityPlayerSP.prevTimeInPortal`).
    pub prev_time_in_portal: f32,
    /// Monotonic renderer tick counter (`EntityRenderer.rendererUpdateCount`) for nausea/portal spin.
    pub renderer_update_count: i32,
    /// `true` when `Potion.confusion` (Nausea) is active (uses 7°/tick spin instead of 20°/tick).
    pub has_nausea: bool,
}

impl Default for CameraFxState {
    fn default() -> Self {
        Self {
            distance_walked: 0.0,
            prev_distance_walked: 0.0,
            camera_yaw: 0.0,
            prev_camera_yaw: 0.0,
            camera_pitch: 0.0,
            prev_camera_pitch: 0.0,
            hurt_time: 0.0,
            hurt_roll_scale: 1.0,
            max_hurt_time: 0.0,
            attacked_at_yaw: 0.0,
            fov_modifier_hand: 1.0,
            fov_modifier_hand_prev: 1.0,
            third_person_mode: 0,
            bob_view: true,
            is_dead: false,
            death_time: 0.0,
            time_in_portal: 0.0,
            prev_time_in_portal: 0.0,
            renderer_update_count: 0,
            has_nausea: false,
        }
    }
}

impl CameraFxState {
    /// Cycles F5 perspective through `0 (1st) -> 1 (3rd back) -> 2 (3rd front) -> 0`.
    #[inline]
    pub fn cycle_third_person(&mut self) {
        self.third_person_mode = (self.third_person_mode + 1) % 3;
    }

    /// Triggers the vanilla 1.8.9 10-tick hurt camera tilt (`EntityLivingBase.performHurtAnimation`
    /// / `EntityPlayerSP.setPlayerSPHealth`), setting `hurt_time = max_hurt_time = 10.0` and
    /// `attacked_at_yaw`.
    #[inline]
    pub fn trigger_hurt(&mut self, attacked_at_yaw: f32) {
        self.hurt_time = 10.0;
        self.max_hurt_time = 10.0;
        self.attacked_at_yaw = attacked_at_yaw;
    }

    /// Advances the 20 Hz smoothed FOV modifier by one client tick
    /// (`EntityRenderer.updateFovModifierHand`).
    #[inline]
    pub fn tick_fov(
        &mut self,
        speed_attr: f64,
        base_walk_speed: f64,
        is_flying: bool,
        bow_use_ticks: u32,
    ) {
        self.fov_modifier_hand_prev = self.fov_modifier_hand;
        self.fov_modifier_hand = update_fov_modifier(
            self.fov_modifier_hand,
            speed_attr,
            base_walk_speed,
            is_flying,
            bow_use_ticks,
        );
    }

    /// Computes the interpolated vertical FOV in degrees for the current frame
    /// (`EntityRenderer.getFOVModifier(partialTicks, true)`), including underwater `60/70`
    /// scaling and death FOV zoom (`EntityRenderer.java:449-456`).
    #[inline]
    pub fn effective_fov(&self, base_fov_deg: f32, in_water: bool, partial_ticks: f32) -> f32 {
        let mut fov = get_fov_modifier(
            base_fov_deg,
            self.fov_modifier_hand_prev,
            self.fov_modifier_hand,
            in_water,
            partial_ticks,
        );
        if self.is_dead || self.death_time > 0.0 {
            fov = apply_death_fov_zoom(fov, self.death_time, partial_ticks);
        }
        fov
    }

    /// Computes the exact vanilla 1.8.9 first-person hand vertical FOV (`EntityRenderer.getFOVModifier(partialTicks, false)`):
    /// base `70.0°` with underwater `60/70` and death zoom, without sprint/bow `fov_modifier_hand`.
    #[inline]
    pub fn hand_fov(&self, in_water: bool, partial_ticks: f32) -> f32 {
        let mut fov = if in_water { 60.0_f32 } else { 70.0_f32 };
        if self.is_dead || self.death_time > 0.0 {
            fov = apply_death_fov_zoom(fov, self.death_time, partial_ticks);
        }
        fov
    }

    /// Builds the combined view-space camera FX matrix (`hurt_or_death * view_bobbing * nausea_wobble`)
    /// matching `EntityRenderer.setupCameraTransform` lines 595-612.
    ///
    /// Left-multiply onto the base camera view matrix (`fx * view`).
    #[inline]
    pub fn view_fx_matrix(&self, partial_ticks: f32) -> Mat4 {
        let mut m = self.hand_fx_matrix(partial_ticks);
        if self.time_in_portal > 0.0 || self.prev_time_in_portal > 0.0 {
            m *= nausea_wobble_matrix(
                self.prev_time_in_portal,
                self.time_in_portal,
                self.renderer_update_count,
                self.has_nausea,
                partial_ticks,
            );
        }
        m
    }

    /// Builds the exact vanilla 1.8.9 first-person hand FX matrix (`EntityRenderer.renderHand`,
    /// lines 651-662): `hurt_or_death * view_bobbing` WITHOUT `nausea_wobble_matrix`.
    #[inline]
    pub fn hand_fx_matrix(&self, partial_ticks: f32) -> Mat4 {
        let hurt = scaled_hurt_camera_matrix(
            self.hurt_time, self.max_hurt_time, self.attacked_at_yaw, partial_ticks, self.hurt_roll_scale,
        );
        let mut m = if self.is_dead || self.death_time > 0.0 {
            death_roll_matrix(self.death_time, partial_ticks) * hurt
        } else {
            hurt
        };
        if self.bob_view {
            m *= view_bobbing_matrix_with_pitch(
                self.prev_distance_walked,
                self.distance_walked,
                self.prev_camera_yaw,
                self.camera_yaw,
                self.prev_camera_pitch,
                self.camera_pitch,
                partial_ticks,
            );
        }
        m
    }
}

/// Computes the instantaneous target player FOV multiplier matching
/// `AbstractClientPlayer.getFovModifier()`.
pub fn player_fov_modifier(
    speed_attr: f64,
    base_walk_speed: f64,
    is_flying: bool,
    bow_use_ticks: u32,
) -> f32 {
    let mut f: f32 = 1.0;

    if is_flying {
        f *= 1.1;
    }

    f = (f as f64 * ((speed_attr / base_walk_speed + 1.0) / 2.0)) as f32;

    if base_walk_speed == 0.0 || !f.is_finite() {
        f = 1.0;
    }

    if bow_use_ticks > 0 {
        let mut pull = bow_use_ticks as f32 / 20.0;
        if pull > 1.0 {
            pull = 1.0;
        } else {
            pull *= pull;
        }
        f *= 1.0 - pull * 0.15;
    }

    f
}

/// Advances the smoothed FOV modifier by one 20 Hz client tick, matching
/// `AbstractClientPlayer.getFovModifier` + `EntityRenderer.updateFovModifierHand`.
///
/// Steps `current` halfway toward the target multiplier and clamps to `0.1..=1.5`.
pub fn update_fov_modifier(
    current: f32,
    speed_attr: f64,
    base_walk_speed: f64,
    is_flying: bool,
    bow_use_ticks: u32,
) -> f32 {
    let target = player_fov_modifier(speed_attr, base_walk_speed, is_flying, bow_use_ticks);
    let mut next = current + (target - current) * 0.5;
    if (target - next).abs() < 1e-4 {
        next = target;
    }

    if next > 1.5 {
        next = 1.5;
    }
    if next < 0.1 {
        next = 0.1;
    }

    next
}

/// Computes the effective vertical FOV in degrees for the current frame, matching
/// `EntityRenderer.getFOVModifier(partialTicks, true)`.
///
/// Interpolates `fov_mod_prev -> fov_mod_cur` by `partial_ticks`, multiplies `base_fov_deg`,
/// and applies the exact vanilla underwater `60.0 / 70.0` factor when `in_water` is `true`.
#[inline]
pub fn get_fov_modifier(
    base_fov_deg: f32,
    fov_mod_prev: f32,
    fov_mod_cur: f32,
    in_water: bool,
    partial_ticks: f32,
) -> f32 {
    let interp = fov_mod_prev + (fov_mod_cur - fov_mod_prev) * partial_ticks;
    let mut fov = base_fov_deg * interp;
    if in_water {
        fov = fov * 60.0 / 70.0;
    }
    fov
}

/// Builds the view-space walk-bobbing transform matching `EntityRenderer.setupViewBobbing`
/// (with `cameraPitch == 0.0`).
///
/// Matches the exact vanilla OpenGL post-multiply sequence:
/// 1. `translate(sin(phase * PI) * bob * 0.5, -abs(cos(phase * PI) * bob), 0)`
/// 2. `rotate_z(sin(phase * PI) * bob * 3.0 deg)`
/// 3. `rotate_x(abs(cos(phase * PI - 0.2) * bob) * 5.0 deg)`
#[cfg(test)]
#[inline]
pub(crate) fn view_bobbing_matrix(
    prev_dist: f32,
    dist: f32,
    prev_cam_yaw: f32,
    cam_yaw: f32,
    partial_ticks: f32,
) -> Mat4 {
    view_bobbing_matrix_with_pitch(
        prev_dist,
        dist,
        prev_cam_yaw,
        cam_yaw,
        0.0,
        0.0,
        partial_ticks,
    )
}

/// Full `EntityRenderer.setupViewBobbing` matrix including `cameraPitch` / `prevCameraPitch`.
pub fn view_bobbing_matrix_with_pitch(
    prev_dist: f32,
    dist: f32,
    prev_cam_yaw: f32,
    cam_yaw: f32,
    prev_cam_pitch: f32,
    cam_pitch: f32,
    partial_ticks: f32,
) -> Mat4 {
    let delta = dist - prev_dist;
    let phase = -(dist + delta * partial_ticks);
    let bob = prev_cam_yaw + (cam_yaw - prev_cam_yaw) * partial_ticks;
    let pitch_bob = prev_cam_pitch + (cam_pitch - prev_cam_pitch) * partial_ticks;
    if bob.abs() < 1e-5 && pitch_bob.abs() < 1e-5 {
        return Mat4::IDENTITY;
    }

    let phase_pi = phase * std::f32::consts::PI;
    let sin_p = phase_pi.sin();
    let cos_p = phase_pi.cos();

    let tx = sin_p * bob * 0.5;
    let ty = -(cos_p * bob).abs();
    let roll_deg = sin_p * bob * 3.0;
    let pitch_deg = ((phase_pi - 0.2).cos() * bob).abs() * 5.0;

    let mut m = Mat4::from_translation(Vec3::new(tx, ty, 0.0))
        * Mat4::from_rotation_z(roll_deg.to_radians())
        * Mat4::from_rotation_x(pitch_deg.to_radians());

    if pitch_bob != 0.0 {
        m *= Mat4::from_rotation_x(pitch_bob.to_radians());
    }

    m
}

/// Builds the view-space hurt camera tilt matrix matching `EntityRenderer.hurtCameraEffect`.
///
/// Returns [`Mat4::IDENTITY`] when `hurt_time - partial_ticks <= 0.0` or `max_hurt_time <= 0.0`.
/// Otherwise applies the exact vanilla `Ry(-attackedAtYaw) * Rz(-sin(f^4 * PI) * 14°) * Ry(attackedAtYaw)`.
pub fn hurt_camera_matrix(
    hurt_time: f32,
    max_hurt_time: f32,
    attacked_at_yaw: f32,
    partial_ticks: f32,
) -> Mat4 {
    scaled_hurt_camera_matrix(hurt_time, max_hurt_time, attacked_at_yaw, partial_ticks, 1.)
}

fn scaled_hurt_camera_matrix(
    hurt_time: f32, max_hurt_time: f32, attacked_at_yaw: f32, partial_ticks: f32, scale: f32,
) -> Mat4 {
    if scale <= 0. {
        return Mat4::IDENTITY;
    }
    let f = hurt_time - partial_ticks;
    if f <= 0.0 || max_hurt_time <= 0.0 {
        return Mat4::IDENTITY;
    }

    let norm = f / max_hurt_time;
    let norm4 = norm * norm * norm * norm;
    let tilt = (norm4 * std::f32::consts::PI).sin();

    let yaw_rad = attacked_at_yaw.to_radians();
    let roll_rad = (-tilt * 14.0 * scale).to_radians();

    Mat4::from_rotation_y(-yaw_rad)
        * Mat4::from_rotation_z(roll_rad)
        * Mat4::from_rotation_y(yaw_rad)
}

/// Applies the exact vanilla 1.8.9 death FOV zoom (`EntityRenderer.getFOVModifier`, lines 449-456):
/// `fov /= (1.0 - 500.0 / (death_time + partial_ticks + 500.0)) * 2.0 + 1.0`.
#[inline]
pub fn apply_death_fov_zoom(fov_deg: f32, death_time: f32, partial_ticks: f32) -> f32 {
    let f1 = (death_time + partial_ticks).max(0.0);
    let denom = (1.0 - 500.0 / (f1 + 500.0)) * 2.0 + 1.0;
    fov_deg / denom
}

/// Builds the exact vanilla 1.8.9 death camera roll tilt matrix (`EntityRenderer.hurtCameraEffect`,
/// lines 486-491): `Rz(40.0 - 8000.0 / (death_time + partial_ticks + 200.0))` degrees.
#[inline]
pub fn death_roll_matrix(death_time: f32, partial_ticks: f32) -> Mat4 {
    let f1 = (death_time + partial_ticks).max(0.0);
    let deg = 40.0 - 8000.0 / (f1 + 200.0);
    Mat4::from_rotation_z(deg.to_radians())
}

/// Builds the exact vanilla 1.8.9 nausea / Nether portal camera wobble matrix
/// (`EntityRenderer.setupCameraTransform`, lines 600-612).
///
/// Returns [`Mat4::IDENTITY`] when the interpolated portal/nausea factor `<= 0.0`.
pub fn nausea_wobble_matrix(
    prev_time_in_portal: f32,
    time_in_portal: f32,
    renderer_update_count: i32,
    has_nausea: bool,
    partial_ticks: f32,
) -> Mat4 {
    let f1 = prev_time_in_portal + (time_in_portal - prev_time_in_portal) * partial_ticks;
    if f1 <= 0.0 {
        return Mat4::IDENTITY;
    }
    let spin_rate = if has_nausea { 7.0_f32 } else { 20.0_f32 };
    let mut f2 = 5.0 / (f1 * f1 + 5.0) - f1 * 0.04;
    f2 = (f2 * f2).max(1e-4);
    let angle = ((renderer_update_count as f32 + partial_ticks) * spin_rate).to_radians();
    let axis = Vec3::new(0.0, 1.0, 1.0).normalize();
    Mat4::from_axis_angle(axis, angle)
        * Mat4::from_scale(Vec3::new(1.0 / f2, 1.0, 1.0))
        * Mat4::from_axis_angle(axis, -angle)
}

/// Linear & exponential (`GL_EXP`) fog parameters for the wgpu terrain/entity shaders matching
/// vanilla 1.8.9 `EntityRenderer.setupFog` and `EntityRenderer.updateFogColor`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FogParams {
    pub start: f32,
    pub end: f32,
    pub color: [f32; 3],
    /// `GL_EXP` exponential fog density (`0.0` = linear fog using `start..=end`;
    /// `> 0.0` = exponential `1 - exp(-density * dist)` for Water / Lava).
    pub density: f32,
}

/// Computes vanilla 1.8.9 terrain fog start/end distances, exponential density, and RGB fog color,
/// matching `EntityRenderer.setupFog(0, partialTicks)` and `EntityRenderer.updateFogColor`.
#[cfg(test)]
pub(crate) fn compute_fog_189(
    in_water: bool,
    in_lava: bool,
    has_blindness: bool,
    sky_fog_rgb: [f32; 3],
    render_distance_blocks: f32,
) -> FogParams {
    compute_fog_189_full(
        in_water,
        in_lava,
        has_blindness,
        0,
        0,
        false,
        sky_fog_rgb,
        render_distance_blocks,
    )
}

/// Full vanilla 1.8.9 `EntityRenderer.setupFog` supporting Respiration (`0..=3`),
/// Water Breathing (`density = 0.01`), Lava (`density = 2.0`), Blindness, and Nether (`dimension == -1`).
#[allow(clippy::too_many_arguments)]
pub fn compute_fog_189_full(
    in_water: bool,
    in_lava: bool,
    has_blindness: bool,
    dimension: i8,
    respiration_level: u8,
    water_breathing: bool,
    sky_fog_rgb: [f32; 3],
    render_distance_blocks: f32,
) -> FogParams {
    if has_blindness {
        let end = 5.0_f32;
        FogParams {
            start: end * 0.25,
            end,
            color: BLINDNESS_FOG_COLOR,
            density: 0.0,
        }
    } else if in_water {
        // Exact `EntityRenderer.java:1624-1632`: GL_EXP density = 0.01 with Water Breathing,
        // else 0.1 - 0.03 * respiration_level (clamped to >= 0.01).
        let density = if water_breathing {
            0.01
        } else {
            (0.1 - (respiration_level as f32) * 0.03).max(0.01)
        };
        let mut resp = (respiration_level as f32) * 0.2;
        if water_breathing {
            resp = resp * 0.3 + 0.6;
        }
        let color = if respiration_level == 0 && !water_breathing {
            WATER_FOG_COLOR
        } else {
            [
                (WATER_FOG_COLOR[0] + resp).clamp(0.0, 1.0),
                (WATER_FOG_COLOR[1] + resp).clamp(0.0, 1.0),
                (WATER_FOG_COLOR[2] + resp).clamp(0.0, 1.0),
            ]
        };
        FogParams {
            start: 0.0,
            end: 20.0,
            color,
            density,
        }
    } else if in_lava {
        // Exact `EntityRenderer.java:1633-1637`: GL_EXP density = 2.0F.
        FogParams {
            start: 0.0,
            end: 1.0,
            color: LAVA_FOG_COLOR,
            density: 2.0,
        }
    } else if dimension == -1 || dimension == 1 {
        // Exact vanilla `WorldProviderHell.doesXZShowFog` AND `WorldProviderEnd.doesXZShowFog`
        // (`EntityRenderer.java:1654-1660`): dense fog in both Nether (-1) and The End (+1)!
        let far = render_distance_blocks.max(0.0);
        let end = far.min(192.0) * 0.5;
        FogParams {
            start: far * 0.05,
            end,
            color: sky_fog_rgb,
            density: 0.0,
        }
    } else {
        let far = render_distance_blocks.max(0.0);
        FogParams {
            start: far * 0.75,
            end: far,
            color: sky_fog_rgb,
            density: 0.0,
        }
    }
}

/// Apply exact vanilla 1.8.9 `EntityRenderer.updateFogColor` (`EntityRenderer.java:1559-1564`)
/// Wither / boss sky darkening (`bossColorModifier` in `0.0..=1.0`) to an RGB fog color.
#[inline]
pub fn apply_boss_fog_darkening(fog_color: [f32; 3], boss_darken_sky: f32) -> [f32; 3] {
    let m = boss_darken_sky.clamp(0.0, 1.0);
    if m <= 0.0 {
        return fog_color;
    }
    [
        fog_color[0] * (1.0 - m) + fog_color[0] * 0.7 * m,
        fog_color[1] * (1.0 - m) + fog_color[1] * 0.6 * m,
        fog_color[2] * (1.0 - m) + fog_color[2] * 0.6 * m,
    ]
}

/// Full vanilla 1.8.9 `EntityRenderer.setupFog` + `updateFogColor` modifiers including
/// Blindness 20-tick fade-out (`blindness_ticks`), Void-Y darkening (`WorldProvider.getVoidFogYFactor()`:
/// `1.0` for Superflat `level_type == "flat"` vs `1/32` otherwise), Wither / boss sky darkening
/// (`boss_darken_sky`), and independent Night Vision fog brightening (`night_vision_brightness`).
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub fn compute_fog_189_vanilla_with_boss_ex(
    in_water: bool,
    in_lava: bool,
    blindness_ticks: i32,
    dimension: i8,
    respiration_level: u8,
    water_breathing: bool,
    night_vision_brightness: f32,
    boss_darken_sky: f32,
    cam_y: f64,
    sky_fog_rgb: [f32; 3],
    render_distance_blocks: f32,
    is_superflat: bool,
) -> FogParams {
    compute_fog_189_vanilla_full(
        in_water,
        in_lava,
        blindness_ticks,
        dimension,
        respiration_level,
        water_breathing,
        night_vision_brightness,
        boss_darken_sky,
        1.0,
        cam_y,
        sky_fog_rgb,
        render_distance_blocks,
        is_superflat,
    )
}

/// Complete vanilla 1.8.9 `EntityRenderer.updateFogColor` + `setupFog` (`EntityRenderer.java:1513-1656`)
/// including smooth cave/underground brightness scaling (`cave_fog_mult = fogColor2..fogColor1`)
/// applied across ALL media and dimensions before Void-Y, Blindness fade-out, Boss, and Night Vision.
#[allow(clippy::too_many_arguments)]
pub fn compute_fog_189_vanilla_full(
    in_water: bool,
    in_lava: bool,
    blindness_ticks: i32,
    dimension: i8,
    respiration_level: u8,
    water_breathing: bool,
    night_vision_brightness: f32,
    boss_darken_sky: f32,
    cave_fog_mult: f32,
    cam_y: f64,
    sky_fog_rgb: [f32; 3],
    render_distance_blocks: f32,
    is_superflat: bool,
) -> FogParams {
    // 1. Select base medium fog color & distance WITHOUT pre-zeroing for Blindness so that
    //    Blindness < 20 ticks fades back into the actual medium (Water/Lava/Nether/End/Air)!
    let mut fog = compute_fog_189_full(
        in_water,
        in_lava,
        false,
        dimension,
        respiration_level,
        water_breathing,
        sky_fog_rgb,
        render_distance_blocks,
    );
    // 2. Exact `EntityRenderer.java:1534-1537`: multiply fog RGB by `fogColor2..fogColor1`
    //    across ALL media and dimensions (Air, Water, Lava, Nether, End).
    let cfm = cave_fog_mult.clamp(0.0, 1.0);
    fog.color[0] *= cfm;
    fog.color[1] *= cfm;
    fog.color[2] *= cfm;

    // 3. Exact `EntityRenderer.java:1538-1557` + `WorldProvider.getVoidFogYFactor()`:
    //    `void_factor = cam_y * (1.0 on FLAT else 1/32)`, combined with Blindness fade-out
    //    before squaring and multiplying the active medium's fog RGB!
    let mut void_factor = if is_superflat {
        cam_y
    } else {
        cam_y * 0.03125
    };
    if blindness_ticks > 0 {
        if blindness_ticks < 20 {
            void_factor *= f64::from(1.0 - (blindness_ticks as f32) / 20.0);
        } else {
            void_factor = 0.0;
        }
    }
    if void_factor < 1.0 {
        if void_factor < 0.0 {
            void_factor = 0.0;
        }
        let sq = (void_factor * void_factor) as f32;
        fog.color[0] *= sq;
        fog.color[1] *= sq;
        fog.color[2] *= sq;
    }

    // 4. Exact `EntityRenderer.java:1605-1620`: Blindness distance & linear fog override.
    if blindness_ticks > 0 {
        let far = render_distance_blocks.max(5.0);
        let mut blind_far = 5.0_f32;
        if blindness_ticks < 20 {
            let fade = 1.0 - (blindness_ticks as f32) / 20.0;
            blind_far = 5.0 + (far - 5.0) * fade;
        }
        fog.start = blind_far * 0.25;
        fog.end = blind_far;
        fog.density = 0.0;
    }
    // 5. Exact `EntityRenderer.java:1559-1564`: Boss / Wither sky darkening modifier.
    if boss_darken_sky > 0.0 {
        fog.color = apply_boss_fog_darkening(fog.color, boss_darken_sky);
    }
    // 6. Exact `EntityRenderer.java:1566-1580`: Independent Night Vision fog brightening
    //    (NOT `else if` on Blindness — applies during Blindness < 20-tick fade-out too!).
    if night_vision_brightness > 0.0 {
        let max_c = fog.color[0].max(fog.color[1]).max(fog.color[2]);
        if max_c > 1e-4 {
            let scale = 1.0 / max_c;
            let nv = night_vision_brightness.clamp(0.0, 1.0);
            for ch in &mut fog.color {
                *ch = (*ch * (1.0 - nv) + (*ch * scale) * nv).clamp(0.0, 1.0);
            }
        }
    }
    fog
}

/// Computes the camera world position and Minecraft 1.8.9 `(yaw_deg, pitch_deg)` for
/// first-person (`0`), third-person back (`1`), and third-person front (`2`) views,
/// matching `EntityRenderer.orientCamera`.
///
/// In modes `1` and `2`, casts 8 corner rays offset by `(±0.1, ±0.1, ±0.1)` around `eye_pos`
/// up to [`THIRD_PERSON_DISTANCE`] (`4.0`) blocks using `raycast_dist(origin, unit_dir, max_dist)`
/// and pulls the camera forward to the closest solid hit.
pub fn orient_camera_third_person<F>(
    eye_pos: [f64; 3],
    yaw_deg: f32,
    pitch_deg: f32,
    third_person_mode: u8,
    raycast_dist: F,
) -> ([f64; 3], f32, f32)
where
    F: Fn([f64; 3], [f64; 3], f64) -> Option<f64>,
{
    orient_camera_adjusted(eye_pos, yaw_deg, pitch_deg, third_person_mode,
        [THIRD_PERSON_DISTANCE, 0., 0.], raycast_dist)
}

/// The complete shoulder vector participates in all eight collision rays.
pub fn orient_camera_adjusted<F>(
    eye_pos: [f64; 3],
    yaw_deg: f32,
    pitch_deg: f32,
    third_person_mode: u8,
    offsets: [f64; 3],
    raycast_dist: F,
) -> ([f64; 3], f32, f32)
where
    F: Fn([f64; 3], [f64; 3], f64) -> Option<f64>,
{
    if third_person_mode == 0 || third_person_mode > 2 {
        return (eye_pos, yaw_deg, pitch_deg);
    }

    // Mirror EntityRenderer.orientCamera:
    //   float f1 = entity.rotationYaw;
    //   float f2 = entity.rotationPitch;
    //   if (thirdPersonView == 2) f2 += 180.0F;
    let yaw_rad = (yaw_deg as f64).to_radians();
    let eval_pitch_deg = if third_person_mode == 2 {
        pitch_deg as f64 + 180.0
    } else {
        pitch_deg as f64
    };
    let pitch_rad = eval_pitch_deg.to_radians();

    // Unit vector from eye_pos toward the desired camera position:
    // Vanilla computes d4 = -sin(yaw)*cos(f2)*dist, d6 = -sin(f2)*dist, d5 = cos(yaw)*cos(f2)*dist
    // and traces to (eye - (d4, d6, d5)), so unit direction toward camera is -look(yaw, f2).
    let dir_x = yaw_rad.sin() * pitch_rad.cos();
    let dir_y = pitch_rad.sin();
    let dir_z = -yaw_rad.cos() * pitch_rad.cos();
    let [distance, lateral, height] = offsets;
    let (cam_dir, mut dist) = if lateral == 0. && height == 0. {
        ([dir_x, dir_y, dir_z], distance)
    } else {
        let side = if third_person_mode == 2 { lateral } else { -lateral };
        let delta = [dir_x * distance + yaw_rad.cos() * side, dir_y * distance + height,
            dir_z * distance + yaw_rad.sin() * side];
        let length = delta.iter().map(|x| x*x).sum::<f64>().sqrt().max(0.001);
        (delta.map(|x| x / length), length)
    };

    // Exact 8-corner ±0.1 box test around eye_pos from EntityRenderer.orientCamera.
    for i in 0..8u8 {
        let ox = ((i & 1) as f64 * 2.0 - 1.0) * THIRD_PERSON_BOX_OFFSET;
        let oy = (((i >> 1) & 1) as f64 * 2.0 - 1.0) * THIRD_PERSON_BOX_OFFSET;
        let oz = (((i >> 2) & 1) as f64 * 2.0 - 1.0) * THIRD_PERSON_BOX_OFFSET;

        let origin = [eye_pos[0] + ox, eye_pos[1] + oy, eye_pos[2] + oz];
        if let Some(hit_d) = raycast_dist(origin, cam_dir, dist)
            && hit_d.is_finite()
        {
            let clamped = hit_d.max(0.0);
            if clamped < dist {
                dist = clamped;
            }
        }
    }

    let cam_pos = [
        eye_pos[0] + cam_dir[0] * dist,
        eye_pos[1] + cam_dir[1] * dist,
        eye_pos[2] + cam_dir[2] * dist,
    ];

    let (out_yaw, out_pitch) = if third_person_mode == 2 {
        (yaw_deg + 180.0, -pitch_deg)
    } else {
        (yaw_deg, pitch_deg)
    };

    (cam_pos, out_yaw, out_pitch)
}

/// Returns `true` if `state` physically blocks the F5 third-person camera raycast,
/// skipping air, liquids, and non-opaque foliage/pass-through blocks (tall grass, flowers,
/// ferns, double plants, saplings, leaves, vines, crops, reeds, lily pads, torches, signs,
/// banners, rails, redstone/tripwire, cobweb, fire, and portals).
#[inline]
pub const fn is_camera_blocking_block(state: u16) -> bool {
    let id = blocks::block_id(state);
    if id == 0 {
        return false;
    }
    let props = block_props(state);
    if props.opaque {
        return true;
    }
    if matches!(
        props.shape,
        BlockShape::Empty | BlockShape::Cross | BlockShape::Liquid | BlockShape::Torch
    ) {
        return false;
    }
    // Skip non-opaque foliage and thin pass-through attachments so F5 cameras do not jerk
    // forward when moving under trees or through tall grass / flowers / vines / signs.
    !matches!(
        id,
        6 // saplings
            | 18 | 161 // leaves / leaves2
            | 27 | 28 | 66 | 157 // rails
            | 30 // cobweb
            | 31 | 32 | 37 | 38 | 39 | 40 // tall grass, dead bush, flowers, mushrooms
            | 50 | 51 | 75 | 76 // torches, fire, redstone torches
            | 55 // redstone wire
            | 59 | 83 | 104 | 105 | 115 | 141 | 142 // crops, reeds, stems, nether wart
            | 63 | 68 | 176 | 177 // signs, banners
            | 69 | 70 | 72 | 77 | 143 | 147 | 148 // levers, pressure plates, buttons
            | 90 | 119 // portals
            | 106 | 111 | 175 // vines, lily pad, double plants
            | 131 | 132 // tripwire hook & tripwire
    )
}

/// Fast 3D Amanatides-Woo DDA voxel raycast against `world` for F5 third-person camera collision,
/// skipping non-opaque foliage and pass-through blocks via [`is_camera_blocking_block`].
pub fn raycast_camera_collision_world(
    world: &ClientWorld,
    origin: [f64; 3],
    unit_dir: [f64; 3],
    max_dist: f64,
) -> Option<f64> {
    if !max_dist.is_finite() || max_dist <= 0.0 {
        return None;
    }
    let mut bx = origin[0].floor() as i32;
    let mut by = origin[1].floor() as i32;
    let mut bz = origin[2].floor() as i32;

    if (0..256).contains(&by) && is_camera_blocking_block(world.get_block(bx, by, bz)) {
        return Some(0.0);
    }

    let step_x = if unit_dir[0] > 0.0 {
        1
    } else if unit_dir[0] < 0.0 {
        -1
    } else {
        0
    };
    let step_y = if unit_dir[1] > 0.0 {
        1
    } else if unit_dir[1] < 0.0 {
        -1
    } else {
        0
    };
    let step_z = if unit_dir[2] > 0.0 {
        1
    } else if unit_dir[2] < 0.0 {
        -1
    } else {
        0
    };

    let t_delta_x = if step_x != 0 {
        (1.0 / unit_dir[0]).abs()
    } else {
        f64::INFINITY
    };
    let t_delta_y = if step_y != 0 {
        (1.0 / unit_dir[1]).abs()
    } else {
        f64::INFINITY
    };
    let t_delta_z = if step_z != 0 {
        (1.0 / unit_dir[2]).abs()
    } else {
        f64::INFINITY
    };

    let mut t_max_x = if step_x > 0 {
        ((bx as f64 + 1.0) - origin[0]) * t_delta_x
    } else if step_x < 0 {
        (origin[0] - bx as f64) * t_delta_x
    } else {
        f64::INFINITY
    };
    let mut t_max_y = if step_y > 0 {
        ((by as f64 + 1.0) - origin[1]) * t_delta_y
    } else if step_y < 0 {
        (origin[1] - by as f64) * t_delta_y
    } else {
        f64::INFINITY
    };
    let mut t_max_z = if step_z > 0 {
        ((bz as f64 + 1.0) - origin[2]) * t_delta_z
    } else if step_z < 0 {
        (origin[2] - bz as f64) * t_delta_z
    } else {
        f64::INFINITY
    };

    for _ in 0..64 {
        let t;
        if t_max_x <= t_max_y && t_max_x <= t_max_z {
            t = t_max_x;
            t_max_x += t_delta_x;
            bx += step_x;
        } else if t_max_y <= t_max_z {
            t = t_max_y;
            t_max_y += t_delta_y;
            by += step_y;
        } else {
            t = t_max_z;
            t_max_z += t_delta_z;
            bz += step_z;
        }
        if t > max_dist {
            return None;
        }
        if (0..256).contains(&by) && is_camera_blocking_block(world.get_block(bx, by, bz)) {
            return Some(t);
        }
    }
    None
}

/// Convenience wrapper around [`orient_camera_third_person`] backed directly by `world`
/// using [`raycast_camera_collision_world`] so non-opaque foliage never obstructs the F5 camera.
pub fn orient_camera_third_person_world(
    world: &ClientWorld,
    eye_pos: [f64; 3],
    yaw_deg: f32,
    pitch_deg: f32,
    third_person_mode: u8,
) -> ([f64; 3], f32, f32) {
    orient_camera_third_person(eye_pos, yaw_deg, pitch_deg, third_person_mode, |o, d, m| {
        raycast_camera_collision_world(world, o, d, m)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn assert_approx(actual: f32, expected: f32, eps: f32, label: &str) {
        assert!(
            (actual - expected).abs() <= eps,
            "{label}: expected {expected}, got {actual} (diff {})",
            (actual - expected).abs()
        );
    }

    fn assert_approx_f64(actual: f64, expected: f64, eps: f64, label: &str) {
        assert!(
            (actual - expected).abs() <= eps,
            "{label}: expected {expected}, got {actual} (diff {})",
            (actual - expected).abs()
        );
    }

    #[test]
    fn fov_modifier_matches_vanilla_walk_sprint_fly_and_bow() {
        // Normal walking: speed_attr == base_walk_speed == 0.1 -> target 1.0
        assert_approx(
            player_fov_modifier(0.1, 0.1, false, 0),
            1.0,
            1e-6,
            "normal walk target",
        );
        assert_approx(
            update_fov_modifier(1.0, 0.1, 0.1, false, 0),
            1.0,
            1e-6,
            "normal walk steady state",
        );

        // Sprinting (+30% speed attribute -> 0.13): (0.13 / 0.1 + 1.0) / 2.0 = 1.15
        assert_approx(
            player_fov_modifier(0.13, 0.1, false, 0),
            1.15,
            1e-6,
            "sprint target",
        );
        // Smooth step: 1.0 + (1.15 - 1.0) * 0.5 = 1.075
        assert_approx(
            update_fov_modifier(1.0, 0.13, 0.1, false, 0),
            1.075,
            1e-6,
            "sprint first tick",
        );

        // Flying at base walk speed: 1.1 * 1.0 = 1.1
        assert_approx(
            player_fov_modifier(0.1, 0.1, true, 0),
            1.1,
            1e-6,
            "flying target",
        );

        // Full bow draw (>= 20 ticks): 1.0 * (1.0 - 0.15) = 0.85
        assert_approx(
            player_fov_modifier(0.1, 0.1, false, 20),
            0.85,
            1e-6,
            "full bow draw target",
        );
        assert_approx(
            player_fov_modifier(0.1, 0.1, false, 40),
            0.85,
            1e-6,
            "overdrawn bow clamps to 0.85",
        );

        // Half bow draw (10 ticks): pull = 0.5, squared = 0.25 -> 1.0 - 0.25 * 0.15 = 0.9625
        assert_approx(
            player_fov_modifier(0.1, 0.1, false, 10),
            0.9625,
            1e-6,
            "half bow quadratic pull",
        );

        // Zero base walk speed guards against division by zero / NaN -> 1.0
        assert_approx(
            player_fov_modifier(0.1, 0.0, false, 0),
            1.0,
            1e-6,
            "zero walk speed fallback",
        );
    }

    #[test]
    fn fov_modifier_clamps_to_vanilla_bounds() {
        // Extreme speed attribute clamps at 1.5
        let high = update_fov_modifier(1.4, 10.0, 0.1, true, 0);
        assert_approx(high, 1.5, 1e-6, "upper clamp 1.5");

        // Negative/zero current with tiny target clamps at 0.1
        let low = update_fov_modifier(0.0, -0.1, 0.1, false, 20);
        assert_approx(low, 0.1, 1e-6, "lower clamp 0.1");
    }

    #[test]
    fn get_fov_modifier_interpolates_and_applies_underwater_ratio() {
        // Normal air interpolation at partial_ticks = 0.5
        let fov_air = get_fov_modifier(70.0, 1.0, 1.2, false, 0.5);
        assert_approx(fov_air, 77.0, 1e-5, "air interpolated fov");

        // Underwater at default 70° FOV -> exact 60° (70 * 60 / 70)
        let fov_water_70 = get_fov_modifier(70.0, 1.0, 1.0, true, 0.0);
        assert_approx(fov_water_70, 60.0, 1e-5, "underwater 70 -> 60");

        // Underwater at Quake Pro 110° FOV -> 110 * 60 / 70
        let fov_water_110 = get_fov_modifier(110.0, 1.0, 1.0, true, 1.0);
        assert_approx(
            fov_water_110,
            110.0 * 60.0 / 70.0,
            1e-5,
            "underwater 110 ratio",
        );
    }

    #[test]
    fn view_bobbing_matrix_is_identity_when_still_and_matches_vanilla_when_walking() {
        let still = view_bobbing_matrix(5.0, 5.0, 0.0, 0.0, 0.5);
        assert!(
            still.abs_diff_eq(Mat4::IDENTITY, 1e-6),
            "still bobbing must be identity, got {still:?}"
        );

        // Walking with known phase & bob amplitude
        let prev_dist = 1.0_f32;
        let dist = 1.4_f32;
        let prev_yaw = 0.08_f32;
        let yaw = 0.10_f32;
        let pt = 0.25_f32;

        let m = view_bobbing_matrix(prev_dist, dist, prev_yaw, yaw, pt);
        let phase = -(dist + (dist - prev_dist) * pt);
        let bob = prev_yaw + (yaw - prev_yaw) * pt;
        let p_pi = phase * std::f32::consts::PI;

        let expected_tx = p_pi.sin() * bob * 0.5;
        let expected_ty = -(p_pi.cos() * bob).abs();

        // Translation lives in column 3 (w_axis) since translation is left-most in T * Rz * Rx
        assert_approx(m.w_axis.x, expected_tx, 1e-6, "bob tx");
        assert_approx(m.w_axis.y, expected_ty, 1e-6, "bob ty");
        assert_approx(m.w_axis.z, 0.0, 1e-6, "bob tz");
        assert!(m.w_axis.y <= 0.0, "vertical bob dip must be <= 0");

        // Upper-left 3x3 must be a pure rotation (det == +1)
        let det = m.determinant();
        assert_approx(det, 1.0, 1e-5, "bob matrix determinant");
    }

    #[test]
    fn hurt_camera_matrix_matches_vanilla_timing_peak_and_attack_yaw() {
        // Not hurt / expired hurt timer -> exact identity
        assert_eq!(hurt_camera_matrix(0.0, 10.0, 0.0, 0.5), Mat4::IDENTITY);
        assert_eq!(hurt_camera_matrix(0.5, 10.0, 45.0, 0.5), Mat4::IDENTITY);
        assert_eq!(hurt_camera_matrix(5.0, 0.0, 0.0, 0.0), Mat4::IDENTITY);

        // Peak tilt occurs when (f / max)^4 == 0.5 -> f = 10 * 0.5^(1/4)
        let peak_hurt = 10.0_f32 * 0.5_f32.powf(0.25);
        let m_peak = hurt_camera_matrix(peak_hurt, 10.0, 0.0, 0.0);
        let expected_peak = Mat4::from_rotation_z((-14.0_f32).to_radians());
        assert!(
            m_peak.abs_diff_eq(expected_peak, 1e-5),
            "peak hurt tilt at yaw=0 must be -14 deg around Z"
        );

        // With attacked_at_yaw = 90°, conjugating Rz(-14°) by Ry(-90°) and Ry(+90°) rotates around X!
        // Ry(-90) * Rz(theta) * Ry(90) == Rx(-theta)
        let m_yaw90 = hurt_camera_matrix(peak_hurt, 10.0, 90.0, 0.0);
        let expected_yaw90 = Mat4::from_rotation_x((14.0_f32).to_radians());
        assert!(
            m_yaw90.abs_diff_eq(expected_yaw90, 1e-5),
            "hurt tilt at attacked_at_yaw=90 should pitch by +14 deg around X"
        );

        // Pure rotation (zero translation, determinant +1)
        assert_approx(m_yaw90.determinant(), 1.0, 1e-5, "hurt matrix det");
        assert!(m_yaw90.w_axis.truncate().abs_diff_eq(Vec3::ZERO, 1e-6));
    }

    #[test]
    fn compute_fog_189_covers_all_modes_and_priority_order() {
        let sky = [0.53, 0.72, 0.96];

        // Normal Overworld terrain fog: start = 0.75 * far, end = far
        let normal = compute_fog_189(false, false, false, sky, 128.0);
        assert_approx(normal.start, 96.0, 1e-5, "normal fog start");
        assert_approx(normal.end, 128.0, 1e-5, "normal fog end");
        assert_eq!(normal.color, sky);

        // Underwater fog
        let water = compute_fog_189(true, false, false, sky, 128.0);
        assert_approx(water.start, 0.0, 1e-5, "water fog start");
        assert_approx(water.end, 20.0, 1e-5, "water fog end");
        assert_eq!(water.color, WATER_FOG_COLOR);

        // Lava fog
        let lava = compute_fog_189(false, true, false, sky, 128.0);
        assert_approx(lava.start, 0.0, 1e-5, "lava fog start");
        assert_approx(lava.end, 1.0, 1e-5, "lava fog end");
        assert_eq!(lava.color, LAVA_FOG_COLOR);

        // Blindness overrides water, lava, and normal fog
        let blind = compute_fog_189(true, true, true, sky, 128.0);
        assert_approx(blind.start, 1.25, 1e-5, "blindness fog start");
        assert_approx(blind.end, 5.0, 1e-5, "blindness fog end");
        assert_eq!(blind.color, BLINDNESS_FOG_COLOR);
    }

    #[test]
    fn orient_camera_third_person_modes_and_8_corner_collision() {
        let eye = [10.0, 65.62, 20.0];

        // Mode 0 (1st person): unchanged, zero raycasts
        let calls = RefCell::new(0usize);
        let (p0, y0, pt0) = orient_camera_third_person(eye, 0.0, 15.0, 0, |_, _, _| {
            *calls.borrow_mut() += 1;
            None
        });
        assert_eq!(p0, eye);
        assert_eq!(y0, 0.0);
        assert_eq!(pt0, 15.0);
        assert_eq!(*calls.borrow(), 0, "1st person must not raycast");

        // Mode 1 (3rd person back), looking +Z (yaw=0, pitch=0), unobstructed:
        // Camera pulls back 4.0 blocks along -Z and casts all 8 ±0.1 corners.
        let origins = RefCell::new(Vec::new());
        let (p1, y1, pt1) = orient_camera_third_person(eye, 0.0, 0.0, 1, |origin, dir, _| {
            origins.borrow_mut().push((origin, dir));
            None
        });
        assert_eq!(origins.borrow().len(), 8, "must cast all 8 box corners");
        assert_approx_f64(p1[0], 10.0, 1e-6, "back cam x");
        assert_approx_f64(p1[1], 65.62, 1e-6, "back cam y");
        assert_approx_f64(p1[2], 16.0, 1e-6, "back cam z (-4)");
        assert_eq!(y1, 0.0);
        assert_eq!(pt1, 0.0);

        // Verify all 8 distinct (±0.1, ±0.1, ±0.1) corner offsets were sampled
        let sampled = origins.borrow();
        for i in 0..8u8 {
            let ex = eye[0] + ((i & 1) as f64 * 2.0 - 1.0) * 0.1;
            let ey = eye[1] + (((i >> 1) & 1) as f64 * 2.0 - 1.0) * 0.1;
            let ez = eye[2] + (((i >> 2) & 1) as f64 * 2.0 - 1.0) * 0.1;
            assert_approx_f64(sampled[i as usize].0[0], ex, 1e-9, "corner x");
            assert_approx_f64(sampled[i as usize].0[1], ey, 1e-9, "corner y");
            assert_approx_f64(sampled[i as usize].0[2], ez, 1e-9, "corner z");
            assert_approx_f64(sampled[i as usize].1[2], -1.0, 1e-9, "back ray dir z");
        }

        // Mode 2 (3rd person front), looking +Z and down 30° (yaw=0, pitch=+30):
        // Player look L = (0, -0.5, +sqrt(3)/2); camera moves +4*L and looks back (yaw=180, pitch=-30).
        let (p2, y2, pt2) = orient_camera_third_person(eye, 0.0, 30.0, 2, |_, _, _| None);
        assert_approx_f64(p2[0], 10.0, 1e-6, "front cam x");
        assert_approx_f64(p2[1], 65.62 - 2.0, 1e-6, "front cam y");
        assert_approx_f64(p2[2], 20.0 + 4.0 * 3.0_f64.sqrt() / 2.0, 1e-6, "front cam z");
        assert_approx(y2, 180.0, 1e-5, "front cam yaw");
        assert_approx(pt2, -30.0, 1e-5, "front cam pitch");

        // Wall collision test: solid wall at z = 18.0 (2.0 blocks behind eye at z = 20.0).
        // The 4 corners at oz = -0.1 start at z = 19.9 and hit the wall at distance 1.9!
        let (p_hit, _, _) = orient_camera_third_person(eye, 0.0, 0.0, 1, |origin, dir, max_d| {
            if dir[2] < -1e-6 {
                let t = (18.0 - origin[2]) / dir[2];
                if t >= 0.0 && t <= max_d {
                    return Some(t);
                }
            }
            None
        });
        assert_approx_f64(p_hit[2], 20.0 - 1.9, 1e-6, "camera pulled forward before wall");
    }

    #[test]
    fn camera_fx_state_helpers_work_together() {
        let mut state = CameraFxState::default();
        assert_eq!(state.third_person_mode, 0);
        assert!(state.bob_view);

        state.cycle_third_person();
        assert_eq!(state.third_person_mode, 1);
        state.cycle_third_person();
        assert_eq!(state.third_person_mode, 2);
        state.cycle_third_person();
        assert_eq!(state.third_person_mode, 0);

        state.tick_fov(0.13, 0.1, false, 0);
        assert_approx(state.fov_modifier_hand_prev, 1.0, 1e-6, "prev fov");
        assert_approx(state.fov_modifier_hand, 1.075, 1e-6, "cur fov");
        assert_approx(
            state.effective_fov(70.0, false, 0.5),
            70.0 * 1.0375,
            1e-4,
            "state effective fov",
        );

        state.bob_view = false;
        assert_eq!(state.view_fx_matrix(0.5), Mat4::IDENTITY);
    }

    #[test]
    fn opengl_vs_glam_sign_conventions_and_fx_order_match_entity_renderer() {
        // 1. Hurt camera tilt at attacked_at_yaw = 0° applies Rz(-14°):
        //    Right-side view-space point (+1, 0, -5) moves DOWN (y < 0),
        //    matching GlStateManager.rotate(-14.0F, 0, 0, 1) (clockwise world roll / left camera lean).
        let peak_hurt = 10.0_f32 * 0.5_f32.powf(0.25);
        let hurt_0 = hurt_camera_matrix(peak_hurt, 10.0, 0.0, 0.0);
        let p_right = hurt_0.transform_point3(Vec3::new(1.0, 0.0, -5.0));
        assert_approx(p_right.x, (14.0_f32).to_radians().cos(), 1e-5, "hurt0 right x");
        assert_approx(p_right.y, -(14.0_f32).to_radians().sin(), 1e-5, "hurt0 right y < 0");
        assert_approx(p_right.z, -5.0, 1e-5, "hurt0 right z");

        // 2. Hurt camera tilt at attacked_at_yaw = 90° equals Rx(+14°):
        //    Forward view-space point (0, 0, -5) moves UP (y > 0), matching camera pitching down.
        let hurt_90 = hurt_camera_matrix(peak_hurt, 10.0, 90.0, 0.0);
        let p_fwd = hurt_90.transform_point3(Vec3::new(0.0, 0.0, -5.0));
        assert_approx(p_fwd.x, 0.0, 1e-5, "hurt90 fwd x");
        assert_approx(p_fwd.y, 5.0 * (14.0_f32).to_radians().sin(), 1e-5, "hurt90 fwd y > 0");
        assert_approx(p_fwd.z, -5.0 * (14.0_f32).to_radians().cos(), 1e-5, "hurt90 fwd z");

        // 3. view_bobbing_matrix_with_pitch with landing/falling cameraPitch matches
        //    T * Rz(roll) * Rx(pitch_deg) * Rx(pitch_bob).
        let bob_with_pitch = view_bobbing_matrix_with_pitch(1.0, 1.4, 0.08, 0.10, 2.0, 6.0, 0.5);
        let bob_no_pitch = view_bobbing_matrix(1.0, 1.4, 0.08, 0.10, 0.5);
        let expected_with_pitch = bob_no_pitch * Mat4::from_rotation_x(4.0_f32.to_radians());
        assert!(
            bob_with_pitch.abs_diff_eq(expected_with_pitch, 1e-6),
            "cameraPitch must post-multiply Rx(pitch_bob)"
        );

        // 4. CameraFxState::view_fx_matrix applies hurt * bob (matching setupCameraTransform order).
        let state = CameraFxState {
            prev_distance_walked: 1.0,
            distance_walked: 1.4,
            prev_camera_yaw: 0.08,
            camera_yaw: 0.10,
            prev_camera_pitch: 2.0,
            camera_pitch: 6.0,
            hurt_time: peak_hurt,
            max_hurt_time: 10.0,
            attacked_at_yaw: 35.0,
            bob_view: true,
            ..CameraFxState::default()
        };
        let expected_fx = hurt_camera_matrix(peak_hurt, 10.0, 35.0, 0.5) * bob_with_pitch;
        assert!(
            state.view_fx_matrix(0.5).abs_diff_eq(expected_fx, 1e-6),
            "view_fx_matrix must equal hurt * bob"
        );

        // 5. Third-person back & front with non-zero yaw (yaw = 90° looking -X, pitch = +30° down):
        //    Player look L = (-cos30, -0.5, 0).
        //    Mode 1 moves +4*(-L) = (+2*sqrt(3), +2, 0); Mode 2 moves +4*L = (-2*sqrt(3), -2, 0)
        //    and looks back with (yaw = 270°, pitch = -30°).
        let eye = [0.0, 64.0, 0.0];
        let (p_back, y_back, pt_back) =
            orient_camera_third_person(eye, 90.0, 30.0, 1, |_, _, _| None);
        assert_approx_f64(p_back[0], 2.0 * 3.0_f64.sqrt(), 1e-6, "yaw90 back x");
        assert_approx_f64(p_back[1], 66.0, 1e-6, "yaw90 back y");
        assert_approx_f64(p_back[2], 0.0, 1e-6, "yaw90 back z");
        assert_approx(y_back, 90.0, 1e-5, "yaw90 back yaw");
        assert_approx(pt_back, 30.0, 1e-5, "yaw90 back pitch");

        let (p_front, y_front, pt_front) =
            orient_camera_third_person(eye, 90.0, 30.0, 2, |_, _, _| None);
        assert_approx_f64(p_front[0], -2.0 * 3.0_f64.sqrt(), 1e-6, "yaw90 front x");
        assert_approx_f64(p_front[1], 62.0, 1e-6, "yaw90 front y");
        assert_approx_f64(p_front[2], 0.0, 1e-6, "yaw90 front z");
        assert_approx(y_front, 270.0, 1e-5, "yaw90 front yaw");
        assert_approx(pt_front, -30.0, 1e-5, "yaw90 front pitch");
    }

    #[test]
    fn third_person_world_raycast_skips_non_opaque_foliage_and_stops_at_solid_stone() {
        let mut world = ClientWorld::new();
        // Place tall grass (31:1), oak leaves (18:0), poppy (38:0), and vine (106:1) directly behind eye.
        world.apply_block_change(10, 65, 19, (31 << 4) | 1);
        world.apply_block_change(10, 65, 18, 18 << 4);
        world.apply_block_change(10, 65, 17, 38 << 4);
        world.apply_block_change(10, 65, 16, (106 << 4) | 1);

        assert!(!is_camera_blocking_block((31 << 4) | 1));
        assert!(!is_camera_blocking_block(18 << 4));
        assert!(!is_camera_blocking_block(38 << 4));
        assert!(!is_camera_blocking_block((106 << 4) | 1));
        assert!(is_camera_blocking_block(blocks::STONE));

        let eye = [10.5, 65.5, 20.5];
        // Looking +Z (yaw=0, pitch=0) in F5 back mode -> camera extends 4 blocks along -Z to z = 16.5,
        // passing cleanly through all foliage!
        let (cam_clear, _, _) = orient_camera_third_person_world(&world, eye, 0.0, 0.0, 1);
        assert_approx_f64(cam_clear[2], 16.5, 1e-6, "F5 camera must pass through foliage");

        // Now place solid stone at (10, 65, 18) (wall face at z = 19.0): camera pulls forward!
        world.apply_block_change(10, 65, 18, blocks::STONE);
        let (cam_blocked, _, _) = orient_camera_third_person_world(&world, eye, 0.0, 0.0, 1);
        assert!(
            cam_blocked[2] > 18.8 && cam_blocked[2] < 19.3,
            "F5 camera must pull forward in front of solid stone, got z={}",
            cam_blocked[2]
        );
    }

    #[test]
    fn death_fov_zoom_death_roll_nausea_wobble_and_exp_fog_density_match_189() {
        // 1. Death FOV zoom (`EntityRenderer.java:449-456`)
        let fov0 = apply_death_fov_zoom(70.0, 0.0, 0.0);
        assert_approx(fov0, 70.0, 1e-5, "death_time=0 starts at base FOV");
        let fov20 = apply_death_fov_zoom(70.0, 20.0, 0.0);
        assert!(fov20 < 70.0 && fov20 > 60.0, "death zoom should narrow FOV: {fov20}");

        // 2. Death camera roll tilt (`EntityRenderer.java:486-491`)
        let roll0 = death_roll_matrix(0.0, 0.0);
        assert!(roll0.abs_diff_eq(Mat4::IDENTITY, 1e-5), "death_time=0 roll is 0 deg");
        let roll20 = death_roll_matrix(20.0, 0.0);
        assert!(!roll20.abs_diff_eq(Mat4::IDENTITY, 1e-3), "death_time=20 tilts camera");

        // 3. Nausea / portal wobble (`EntityRenderer.java:600-612`)
        assert_eq!(nausea_wobble_matrix(0.0, 0.0, 10, false, 0.5), Mat4::IDENTITY);
        let wob = nausea_wobble_matrix(0.5, 0.6, 15, true, 0.5);
        assert!(!wob.abs_diff_eq(Mat4::IDENTITY, 1e-3), "active nausea must distort view");

        // 4. GL_EXP fog densities (`EntityRenderer.java:1624-1637`)
        let air = compute_fog_189(false, false, false, [0.5, 0.7, 1.0], 128.0);
        assert_approx(air.density, 0.0, 1e-6, "air uses linear fog");
        let water = compute_fog_189(true, false, false, [0.5, 0.7, 1.0], 128.0);
        assert_approx(water.density, 0.1, 1e-6, "water GL_EXP density 0.1");
        let water_resp3 = compute_fog_189_full(true, false, false, 0, 3, false, [0.5, 0.7, 1.0], 128.0);
        assert_approx(water_resp3.density, 0.01, 1e-6, "respiration 3 density 0.01");
        let water_wb = compute_fog_189_full(true, false, false, 0, 0, true, [0.5, 0.7, 1.0], 128.0);
        assert_approx(water_wb.density, 0.01, 1e-6, "water breathing density 0.01");
        let lava = compute_fog_189(false, true, false, [0.5, 0.7, 1.0], 128.0);
        assert_approx(lava.density, 2.0, 1e-6, "lava GL_EXP density 2.0");
    }

    #[test]
    fn night_vision_applies_independently_of_blindness_fade_and_boss_darkens_fog() {
        let sky = [0.4, 0.5, 0.8];
        // Blindness fading out at y=64 (`var29 = 64 * 1/32 = 2.0`):
        // At 15 ticks left (< 20): `var29 = 2.0 * (1 - 15/20) = 0.5 -> sq = 0.25` (`EntityRenderer.java:1538-1557`)
        // + active Night Vision must brighten the faded fog!
        let blind_only = compute_fog_189_vanilla_with_boss_ex(
            false, false, 15, 0, 0, false, 0.0, 0.0, 64.0, sky, 128.0, false,
        );
        let blind_nv = compute_fog_189_vanilla_with_boss_ex(
            false, false, 15, 0, 0, false, 1.0, 0.0, 64.0, sky, 128.0, false,
        );
        assert!(blind_nv.color[2] > blind_only.color[2] + 0.5);
        assert_approx(blind_nv.color[2], 1.0, 1e-5, "max channel scales to 1.0 with full NV");

        // Full blindness (>= 20 ticks) stays pitch black even with Night Vision (no NaN/Inf).
        let full_blind_nv = compute_fog_189_vanilla_with_boss_ex(
            false, false, 40, 0, 0, false, 1.0, 0.0, 64.0, sky, 128.0, false,
        );
        assert_eq!(full_blind_nv.color, BLINDNESS_FOG_COLOR);

        // Boss sky darkening scales R by 0.7 and G/B by 0.6 at full modifier (`EntityRenderer.java:1559-1564`).
        let boss = compute_fog_189_vanilla_with_boss_ex(
            false, false, 0, 0, 0, false, 0.0, 1.0, 64.0, sky, 128.0, false,
        );
        assert_approx(boss.color[0], sky[0] * 0.7, 1e-6, "boss fog R");
        assert_approx(boss.color[1], sky[1] * 0.6, 1e-6, "boss fog G");
        assert_approx(boss.color[2], sky[2] * 0.6, 1e-6, "boss fog B");
    }

    #[test]
    fn superflat_void_fog_preserves_bright_daytime_horizon_at_y4() {
        let daytime_sky = [0.75, 0.85, 1.0];

        // On Superflat (`WorldType.FLAT`), `getVoidFogYFactor() == 1.0`, so `cam_y = 4.0`
        // (`void_factor = 4.0 >= 1.0`) must NOT darken the horizon or clouds!
        let flat_y4 = compute_fog_189_vanilla_with_boss_ex(
            false,
            false,
            0,
            0,
            0,
            false,
            0.0,
            0.0,
            4.0,
            daytime_sky,
            128.0,
            true,
        );
        assert_eq!(flat_y4.color, daytime_sky);

        // On a normal Overworld (`is_superflat == false`), `cam_y = 4.0` darkens by `(4/32)^2 = 1/64`.
        let default_y4 = compute_fog_189_vanilla_with_boss_ex(
            false,
            false,
            0,
            0,
            0,
            false,
            0.0,
            0.0,
            4.0,
            daytime_sky,
            128.0,
            false,
        );
        let sq = (4.0_f32 / 32.0) * (4.0_f32 / 32.0);
        assert_approx(default_y4.color[0], daytime_sky[0] * sq, 1e-6, "default y=4 R");
        assert_approx(default_y4.color[1], daytime_sky[1] * sq, 1e-6, "default y=4 G");
        assert_approx(default_y4.color[2], daytime_sky[2] * sq, 1e-6, "default y=4 B");

        // On Superflat below y=1 (`cam_y = 0.5`), `void_factor = 0.5` darkens by `0.25`; below 0 -> pitch black.
        let flat_y05 = compute_fog_189_vanilla_with_boss_ex(
            false,
            false,
            0,
            0,
            0,
            false,
            0.0,
            0.0,
            0.5,
            daytime_sky,
            128.0,
            true,
        );
        assert_approx(flat_y05.color[0], daytime_sky[0] * 0.25, 1e-6, "flat y=0.5 R");
        let flat_void = compute_fog_189_vanilla_with_boss_ex(
            false,
            false,
            0,
            0,
            0,
            false,
            0.0,
            0.0,
            -1.0,
            daytime_sky,
            128.0,
            true,
        );
        assert_eq!(flat_void.color, [0.0, 0.0, 0.0]);

        // Verify `CameraFxState::trigger_hurt` sets vanilla 10-tick hurt timer & yaw.
        let mut fx = CameraFxState::default();
        fx.trigger_hurt(0.0);
        assert_eq!(fx.hurt_time, 10.0);
        assert_eq!(fx.max_hurt_time, 10.0);
        assert_eq!(fx.attacked_at_yaw, 0.0);
    }

    #[test]
    fn pass3_hand_fx_excludes_nausea_and_fog_full_blindness_cave_void_parity() {
        // 1. `EntityRenderer.renderHand` applies hurt/view-bobbing ONLY (NO nausea/portal wobble).
        let mut fx = CameraFxState::default();
        fx.time_in_portal = 0.8;
        fx.prev_time_in_portal = 0.8;
        fx.renderer_update_count = 20;
        let world_fx = fx.view_fx_matrix(0.5);
        let hand_fx = fx.hand_fx_matrix(0.5);
        assert_ne!(world_fx, Mat4::IDENTITY, "world view_fx must wobble under nausea");
        assert_eq!(hand_fx, Mat4::IDENTITY, "hand_fx_matrix must NOT wobble under nausea");

        // 2. Blindness fade (< 20 ticks) underwater preserves Water blue base fog instead of Overworld sky!
        //    Exact `EntityRenderer.java:1538-1557`: at y=32 (`void_factor = 32 * 1/32 = 1.0`),
        //    10 ticks left multiplies by `1 - 10/20 = 0.5 -> sq = 0.25`; at y=64 (`void_factor = 2.0`),
        //    15 ticks left multiplies by `1 - 15/20 = 0.25 -> 0.5 -> sq = 0.25`!
        let sky = [0.6, 0.7, 0.9];
        let blind_water_y32 = compute_fog_189_vanilla_full(
            true,
            false,
            10, // y=32 -> var29 = 1.0 * 0.5 = 0.5 -> sq = 0.25
            0,
            0,
            false,
            0.0,
            0.0,
            1.0,
            32.0,
            sky,
            128.0,
            false,
        );
        // Vanilla water base = [0.02, 0.02, 0.20]; scaled by 0.25 = [0.005, 0.005, 0.05]
        assert_approx(blind_water_y32.color[0], 0.02 * 0.25, 1e-6, "blind water y32 R");
        assert_approx(blind_water_y32.color[1], 0.02 * 0.25, 1e-6, "blind water y32 G");
        assert_approx(blind_water_y32.color[2], 0.20 * 0.25, 1e-6, "blind water y32 B");

        let blind_water_y64_10t = compute_fog_189_vanilla_full(
            true,
            false,
            10, // y=64 -> var29 = 2.0 * 0.5 = 1.0 (not < 1.0 -> full water base color!)
            0,
            0,
            false,
            0.0,
            0.0,
            1.0,
            64.0,
            sky,
            128.0,
            false,
        );
        assert_approx(blind_water_y64_10t.color[2], 0.20, 1e-6, "blind water y64 10t B");

        // 3. `fogColor2..fogColor1` cave multiplier applies to Water & Nether too (`EntityRenderer.java:1534-1537`)
        let cave_water = compute_fog_189_vanilla_full(
            true,
            false,
            0,
            0,
            0,
            false,
            0.0,
            0.0,
            0.5,
            64.0,
            sky,
            128.0,
            false,
        );
        assert_approx(cave_water.color[2], 0.20 * 0.5, 1e-6, "cave water B");

        // 4. End Void-Y darkening (`WorldProvider.getVoidFogYFactor() = 1/32` applies across all dimensions!)
        let end_y8 = compute_fog_189_vanilla_full(
            false,
            false,
            0,
            1, // End
            0,
            false,
            0.0,
            0.0,
            1.0,
            8.0, // void_factor = 8/32 = 0.25 -> sq = 0.0625
            [0.09, 0.08, 0.11],
            128.0,
            false,
        );
        assert_approx(end_y8.color[0], 0.09 * 0.0625, 1e-6, "end y=8 R");
        assert_approx(end_y8.color[2], 0.11 * 0.0625, 1e-6, "end y=8 B");
    }
}
