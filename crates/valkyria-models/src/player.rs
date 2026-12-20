//! Exact Minecraft 1.8.9 `ModelPlayer` geometry (Steve 4px & Alex 3px slim arms),
//! all 5 outer 64×64 skin wear layers (`ModelPlayer.java:36-65`), riding/bow/death poses,
//! and `ModelPlayer.bipedCape` (`10×16×1`) mesh builder.

use core::f32::consts::{FRAC_PI_2, FRAC_PI_6, PI};
use glam::{Mat4, Vec3};

use crate::biped::{
    DEFAULT_COLOR, HURT_FLASH_COLOR, LIVING_ENTITY_Y_OFFSET, PLAYER_RENDER_SCALE,
    PLAYER_RIDING_Y_OFFSET as BIPED_PLAYER_RIDING_Y_OFFSET, wrap_degrees,
};
use crate::box_mesh::{
    BOX_INDEX_COUNT, BOX_VERTEX_COUNT, EntityVertex, GpuEntityBoxInstance, MODEL_SCALE,
    ModelBoxPart, fast_cos_f32, fast_sin_cos_f32, fast_sin_f32, pack_rgba8_unorm,
    upside_down_world_matrix,
};

/// Exact vanilla 1.8.9 `EntityPlayer.getYOffset()` vertical sitting offset (`-0.35` blocks) so
/// Steve sits cleanly inside a minecart/boat or flush on a horse saddle.
pub const PLAYER_RIDING_Y_OFFSET: f32 = BIPED_PLAYER_RIDING_Y_OFFSET;

/// `PI / 10.0` (`0.31415927`), used by `ModelBiped` for held item, sword-blocking, and riding leg spread.
const FRAC_PI_10: f32 = 0.314_159_27;
/// `PI / 5.0` (`0.62831855`), used by `ModelBiped` for riding arm & leg pitch.
const FRAC_PI_5: f32 = PI / 5.0;

/// Total cuboid parts in the full 1.8.9 `ModelPlayer` (7 base/headwear + 5 outer skin wear layers).
pub const PLAYER_MODEL_PART_COUNT: usize = 12;
/// Total vertices emitted per [`build_player_mesh`] call (`12 * 24 = 288`).
pub const PLAYER_MODEL_VERTEX_COUNT: usize = PLAYER_MODEL_PART_COUNT * BOX_VERTEX_COUNT;
/// Total indices emitted per [`build_player_mesh`] call (`12 * 36 = 432`).
pub const PLAYER_MODEL_INDEX_COUNT: usize = PLAYER_MODEL_PART_COUNT * BOX_INDEX_COUNT;

/// Vanilla 1.8.9 cape texture sheet width in pixels (`ModelPlayer.bipedCape`, `64×32`).
pub const PLAYER_CAPE_TEX_WIDTH: f32 = 64.0;
/// Vanilla 1.8.9 cape texture sheet height in pixels (`ModelPlayer.bipedCape`, `64×32`).
pub const PLAYER_CAPE_TEX_HEIGHT: f32 = 32.0;

/// Vertices emitted per [`build_cape_mesh`] call (`1` cuboid = `24`).
pub const PLAYER_CAPE_VERTEX_COUNT: usize = BOX_VERTEX_COUNT;
/// Indices emitted per [`build_cape_mesh`] call (`1` cuboid = `36`).
pub const PLAYER_CAPE_INDEX_COUNT: usize = BOX_INDEX_COUNT;

/// Extended animation state for rendering a full Minecraft 1.8.9 `ModelPlayer`
/// with slim-arm (Alex) support, riding pose, death tip-over, and bow aiming.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PlayerAnimState {
    /// Cumulative walk distance phase (`limbSwing`).
    pub limb_swing: f32,
    /// Walk speed amplitude in `0.0..=1.0` (`limbSwingAmount`).
    pub limb_swing_amount: f32,
    /// Entity lifetime in ticks (`ticksExisted + partialTicks`), driving idle breathing sway.
    pub age_in_ticks: f32,
    /// World head yaw in degrees (`rotationYawHead`); net head yaw is `wrap(head_yaw - body_yaw)`.
    pub head_yaw_deg: f32,
    /// Head pitch in degrees (`rotationPitch`, positive looks downward).
    pub head_pitch_deg: f32,
    /// World body yaw in degrees (`renderYawOffset`, `0` faces South `+Z`, `90` faces West `-X`).
    pub body_yaw_deg: f32,
    /// Attack swing progress in `0.0..=1.0` (`swingProgress`).
    pub swing_progress: f32,
    /// Whether the player is sneaking (body tilts forward `0.5` rad and lowers slightly).
    pub is_sneaking: bool,
    /// Right-hand held item pose: `0 = none`, `1 = holding`, `3 = sword blocking`.
    pub held_item_right: u8,
    /// Legacy alias for bow aiming (`ModelBiped.aimedBow`).
    pub aimed_bow: bool,
    /// Applies the red hurt flash tint (`[1.0, 0.45, 0.45, 1.0]`) when `true`.
    pub hurt_flash: bool,
    /// Uses 3px Alex slim arms and slim armwear (`ModelPlayer(scale, true)`).
    pub slim_arms: bool,
    /// Applies vanilla seated riding pose (`ModelBiped.isRiding`).
    pub is_riding: bool,
    /// Death animation elapsed ticks (`0.0..=20.0`), rotating the body up to `90°` sideways.
    pub death_time: f32,
    /// Raises both arms into the vanilla 1.8.9 bow-aiming pose.
    pub aiming_bow: bool,
    /// Bitmask of hidden outer skin layers (`!skin_parts & 0x7F` from DataWatcher index 10):
    /// bit 1 = jacket, bit 2 = left sleeve, bit 3 = right sleeve, bit 4 = left pants,
    /// bit 5 = right pants, bit 6 = hat (`0` = all visible, default).
    pub hidden_skin_parts: u8,
    /// Exact vanilla `RenderPlayer.setModelVisibilities` (`RenderPlayer.java:57-60`):
    /// when `true` (Spectator mode), renders ONLY `head` and `headwear`.
    pub head_only: bool,
    /// Exact vanilla `RenderPlayer.rotateCorpse` (`RenderPlayer.java:147-155`):
    /// when `Some(bed_orientation_deg)` and alive (`death_time <= 0.0`), lies horizontally
    /// in bed using `rotate_y(bed_orientation_deg) * rotate_z(90°) * rotate_y(270°)`.
    pub sleeping_bed_yaw_deg: Option<f32>,
}

impl From<crate::biped::PlayerAnimState> for PlayerAnimState {
    fn from(base: crate::biped::PlayerAnimState) -> Self {
        Self {
            limb_swing: base.limb_swing,
            limb_swing_amount: base.limb_swing_amount,
            age_in_ticks: base.age_in_ticks,
            head_yaw_deg: base.head_yaw_deg,
            head_pitch_deg: base.head_pitch_deg,
            body_yaw_deg: base.body_yaw_deg,
            swing_progress: base.swing_progress,
            is_sneaking: base.is_sneaking,
            held_item_right: base.held_item_right,
            aimed_bow: base.aimed_bow,
            hurt_flash: base.hurt_flash,
            slim_arms: false,
            is_riding: false,
            death_time: 0.0,
            aiming_bow: base.aimed_bow,
            hidden_skin_parts: 0,
            head_only: false,
            sleeping_bed_yaw_deg: None,
        }
    }
}

impl PlayerAnimState {
    /// Converts this extended state back into the base [`crate::biped::PlayerAnimState`].
    #[must_use]
    pub const fn to_biped_state(&self) -> crate::biped::PlayerAnimState {
        crate::biped::PlayerAnimState {
            limb_swing: self.limb_swing,
            limb_swing_amount: self.limb_swing_amount,
            age_in_ticks: self.age_in_ticks,
            head_yaw_deg: self.head_yaw_deg,
            head_pitch_deg: self.head_pitch_deg,
            body_yaw_deg: self.body_yaw_deg,
            swing_progress: self.swing_progress,
            is_sneaking: self.is_sneaking,
            held_item_right: self.held_item_right,
            aimed_bow: self.aimed_bow || self.aiming_bow,
            hurt_flash: self.hurt_flash,
        }
    }
}

/// Computes the exact vanilla `RendererLivingEntity.rotateCorpse` (`RendererLivingEntity.java:293`)
/// sideways death roll in degrees (`0.0..=90.0`) from `death_time`:
/// `f = sqrt(((death_time - 1.0).max(0.0) / 20.0) * 1.6).min(1.0) * 90.0`.
#[inline]
#[must_use]
pub fn death_tip_angle_deg(death_time: f32) -> f32 {
    if !death_time.is_finite() || death_time <= 1.0 {
        return 0.0;
    }
    let f = (((death_time - 1.0).max(0.0) / 20.0) * 1.6).sqrt().min(1.0);
    f * 90.0
}

/// Complete 12-part Minecraft 1.8.9 `ModelPlayer` (`64×64` skin sheet), containing all 7 core
/// `ModelBiped` parts plus all 5 outer skin wear layers (`ModelPlayer.java:36-65`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModelPlayer {
    pub head: ModelBoxPart,
    pub headwear: ModelBoxPart,
    pub body: ModelBoxPart,
    pub right_arm: ModelBoxPart,
    pub left_arm: ModelBoxPart,
    pub right_leg: ModelBoxPart,
    pub left_leg: ModelBoxPart,
    /// Outer jacket layer (`bipedBodyWear`, `(16, 32)`, `8×12×4`, `+0.25`).
    pub body_wear: ModelBoxPart,
    /// Outer left sleeve (`bipedLeftArmwear`, `(48, 48)`, `4×12×4` or `3×12×4` Alex, `+0.25`).
    pub left_armwear: ModelBoxPart,
    /// Outer right sleeve (`bipedRightArmwear`, `(40, 32)`, `4×12×4` or `3×12×4` Alex, `+0.25`).
    pub right_armwear: ModelBoxPart,
    /// Outer left pant leg (`bipedLeftLegwear`, `(0, 48)`, `4×12×4`, `+0.25`).
    pub left_legwear: ModelBoxPart,
    /// Outer right pant leg (`bipedRightLegwear`, `(0, 32)`, `4×12×4`, `+0.25`).
    pub right_legwear: ModelBoxPart,
    /// Whether this instance uses 3px Alex slim arms (`smallArms`).
    pub slim_arms: bool,
}

impl Default for ModelPlayer {
    fn default() -> Self {
        Self::new(false)
    }
}

impl ModelPlayer {
    /// Constructs a vanilla 1.8.9 `ModelPlayer` on the `64×64` skin layout.
    ///
    /// - `slim_arms = false`: classic 4px Steve arms & sleeves (`ModelPlayer.java:46-55`).
    /// - `slim_arms = true`: 3px Alex slim arms & sleeves (`ModelPlayer.java:36-45`).
    #[must_use]
    pub const fn new(slim_arms: bool) -> Self {
        let (right_arm, left_arm, right_armwear, left_armwear) = if slim_arms {
            (
                ModelBoxPart::new(40, 16, [-2.0, -2.0, -2.0], [3, 12, 4], 0.0, [-5.0, 2.5, 0.0]),
                ModelBoxPart::new(32, 48, [-1.0, -2.0, -2.0], [3, 12, 4], 0.0, [5.0, 2.5, 0.0]),
                ModelBoxPart::new(
                    40,
                    32,
                    [-2.0, -2.0, -2.0],
                    [3, 12, 4],
                    0.25,
                    [-5.0, 2.5, 0.0],
                ),
                ModelBoxPart::new(
                    48,
                    48,
                    [-1.0, -2.0, -2.0],
                    [3, 12, 4],
                    0.25,
                    [5.0, 2.5, 0.0],
                ),
            )
        } else {
            (
                ModelBoxPart::new(40, 16, [-3.0, -2.0, -2.0], [4, 12, 4], 0.0, [-5.0, 2.0, 0.0]),
                ModelBoxPart::new(32, 48, [-1.0, -2.0, -2.0], [4, 12, 4], 0.0, [5.0, 2.0, 0.0]),
                ModelBoxPart::new(
                    40,
                    32,
                    [-3.0, -2.0, -2.0],
                    [4, 12, 4],
                    0.25,
                    [-5.0, 2.0, 0.0],
                ),
                ModelBoxPart::new(
                    48,
                    48,
                    [-1.0, -2.0, -2.0],
                    [4, 12, 4],
                    0.25,
                    [5.0, 2.0, 0.0],
                ),
            )
        };

        Self {
            head: ModelBoxPart::new(0, 0, [-4.0, -8.0, -4.0], [8, 8, 8], 0.0, [0.0, 0.0, 0.0]),
            headwear: ModelBoxPart::new(
                32,
                0,
                [-4.0, -8.0, -4.0],
                [8, 8, 8],
                0.5,
                [0.0, 0.0, 0.0],
            ),
            body: ModelBoxPart::new(16, 16, [-4.0, 0.0, -2.0], [8, 12, 4], 0.0, [0.0, 0.0, 0.0]),
            right_arm,
            left_arm,
            right_leg: ModelBoxPart::new(
                0,
                16,
                [-2.0, 0.0, -2.0],
                [4, 12, 4],
                0.0,
                [-1.9, 12.0, 0.0],
            ),
            left_leg: ModelBoxPart::new(
                16,
                48,
                [-2.0, 0.0, -2.0],
                [4, 12, 4],
                0.0,
                [1.9, 12.0, 0.0],
            ),
            body_wear: ModelBoxPart::new(
                16,
                32,
                [-4.0, 0.0, -2.0],
                [8, 12, 4],
                0.25,
                [0.0, 0.0, 0.0],
            ),
            left_armwear,
            right_armwear,
            left_legwear: ModelBoxPart::new(
                0,
                48,
                [-2.0, 0.0, -2.0],
                [4, 12, 4],
                0.25,
                [1.9, 12.0, 0.0],
            ),
            right_legwear: ModelBoxPart::new(
                0,
                32,
                [-2.0, 0.0, -2.0],
                [4, 12, 4],
                0.25,
                [-1.9, 12.0, 0.0],
            ),
            slim_arms,
        }
    }

    /// Returns all 12 parts in `ModelPlayer.render` draw order (inner body/limbs then outer wear layers).
    #[must_use]
    pub fn parts(&self) -> [&ModelBoxPart; PLAYER_MODEL_PART_COUNT] {
        [
            &self.head,
            &self.body,
            &self.right_arm,
            &self.left_arm,
            &self.right_leg,
            &self.left_leg,
            &self.headwear,
            &self.body_wear,
            &self.right_armwear,
            &self.left_armwear,
            &self.right_legwear,
            &self.left_legwear,
        ]
    }

    /// Returns only the 5 outer second-layer skin wear parts (`ModelPlayer.java:36-65`).
    #[must_use]
    pub fn outer_wear_parts(&self) -> [&ModelBoxPart; 5] {
        [
            &self.body_wear,
            &self.left_armwear,
            &self.right_armwear,
            &self.left_legwear,
            &self.right_legwear,
        ]
    }

    /// Applies exact vanilla 1.8.9 `ModelBiped.setRotationAngles` + `ModelPlayer.setRotationAngles`
    /// math (including riding, sneaking, sword block-hit, attack swing, bow aiming, and syncing all
    /// 5 outer wear layers + headwear to their parent limbs).
    pub fn set_rotation_angles(&mut self, anim: &PlayerAnimState) {
        let net_head_yaw_deg = wrap_degrees(anim.head_yaw_deg - anim.body_yaw_deg);
        self.head.rotate_y = net_head_yaw_deg.to_radians();
        self.head.rotate_x = anim.head_pitch_deg.to_radians();
        self.head.rotate_z = 0.0;

        let arm_pivot_y = if self.slim_arms { 2.5 } else { 2.0 };

        // Walking arm & leg swing (ModelBiped.java:96-103).
        let swing_amp = anim.limb_swing_amount;
        let (arm_swing, leg_swing) = if swing_amp != 0.0 {
            let cos_phase = fast_cos_f32(anim.limb_swing * 0.6662);
            (cos_phase * swing_amp, cos_phase * 1.4 * swing_amp)
        } else {
            (0.0, 0.0)
        };
        self.right_arm.rotate_x = -arm_swing;
        self.left_arm.rotate_x = arm_swing;
        self.right_arm.rotate_z = 0.0;
        self.left_arm.rotate_z = 0.0;

        self.right_leg.rotate_x = leg_swing;
        self.left_leg.rotate_x = -leg_swing;
        self.right_leg.rotate_y = 0.0;
        self.left_leg.rotate_y = 0.0;
        self.right_leg.rotate_z = 0.0;
        self.left_leg.rotate_z = 0.0;

        // Seated riding pose (ModelBiped.java:104-114).
        if anim.is_riding {
            self.right_arm.rotate_x += -FRAC_PI_5;
            self.left_arm.rotate_x += -FRAC_PI_5;
            self.right_leg.rotate_x = -FRAC_PI_5 * 2.0;
            self.left_leg.rotate_x = -FRAC_PI_5 * 2.0;
            self.right_leg.rotate_y = FRAC_PI_10;
            self.left_leg.rotate_y = -FRAC_PI_10;
        }

        // Held item / sword block-hit pose (ModelBiped.java:117-132).
        self.right_arm.rotate_y = 0.0;
        self.right_arm.rotate_z = 0.0;
        match anim.held_item_right {
            1 => {
                self.right_arm.rotate_x = self.right_arm.rotate_x * 0.5 - FRAC_PI_10;
            }
            3 => {
                self.right_arm.rotate_x = self.right_arm.rotate_x * 0.5 - FRAC_PI_10 * 3.0;
                self.right_arm.rotate_y = -FRAC_PI_6;
            }
            _ => {}
        }
        self.left_arm.rotate_y = 0.0;

        // Attack swing arc (ModelBiped.java:133-152).
        self.body.rotate_y = 0.0;
        self.body.rotate_z = 0.0;
        self.right_arm.pivot = [-5.0, arm_pivot_y, 0.0];
        self.left_arm.pivot = [5.0, arm_pivot_y, 0.0];
        if anim.swing_progress > 0.0 {
            let swing = anim.swing_progress.clamp(0.0, 1.0);
            self.body.rotate_y = fast_sin_f32(swing.sqrt() * PI * 2.0) * 0.2;
            let (sin_body, cos_body) = fast_sin_cos_f32(self.body.rotate_y);
            self.right_arm.pivot[2] = sin_body * 5.0;
            self.right_arm.pivot[0] = -cos_body * 5.0;
            self.left_arm.pivot[2] = -sin_body * 5.0;
            self.left_arm.pivot[0] = cos_body * 5.0;

            self.right_arm.rotate_y += self.body.rotate_y;
            self.left_arm.rotate_y += self.body.rotate_y;
            self.left_arm.rotate_x += self.body.rotate_y;

            let mut f = 1.0 - swing;
            f *= f;
            f *= f;
            f = 1.0 - f;
            let f1 = fast_sin_f32(f * PI);
            let sin_swing_pi = fast_sin_f32(swing * PI);
            let f2 = sin_swing_pi * -(self.head.rotate_x - 0.7) * 0.75;
            self.right_arm.rotate_x -= f1 * 1.2 + f2;
            self.right_arm.rotate_y += self.body.rotate_y * 2.0;
            self.right_arm.rotate_z += sin_swing_pi * -0.4;
        }

        // Sneaking body tilt and hip/head offset (ModelBiped.java:154-170).
        // Cannot sneak while seated riding a vehicle/horse.
        if anim.is_sneaking && !anim.is_riding {
            self.body.rotate_x = 0.5;
            self.right_arm.rotate_x += 0.4;
            self.left_arm.rotate_x += 0.4;
            self.right_leg.pivot[2] = 4.0;
            self.left_leg.pivot[2] = 4.0;
            self.right_leg.pivot[1] = 9.0;
            self.left_leg.pivot[1] = 9.0;
            self.head.pivot[1] = 1.0;
        } else {
            self.body.rotate_x = 0.0;
            self.right_leg.pivot[2] = 0.1;
            self.left_leg.pivot[2] = 0.1;
            self.right_leg.pivot[1] = 12.0;
            self.left_leg.pivot[1] = 12.0;
            self.head.pivot[1] = 0.0;
        }

        // Idle arm breathing sway (ModelBiped.java:172-175).
        let sway_z = fast_cos_f32(anim.age_in_ticks * 0.09) * 0.05 + 0.05;
        let sway_x = fast_sin_f32(anim.age_in_ticks * 0.067) * 0.05;
        self.right_arm.rotate_z += sway_z;
        self.left_arm.rotate_z -= sway_z;
        self.right_arm.rotate_x += sway_x;
        self.left_arm.rotate_x -= sway_x;

        // Vanilla bow-aim pose (ModelBiped.java:176-191).
        if anim.aiming_bow || anim.aimed_bow {
            self.right_arm.rotate_z = 0.0;
            self.left_arm.rotate_z = 0.0;
            self.right_arm.rotate_y = -0.1 + self.head.rotate_y;
            self.left_arm.rotate_y = 0.1 + self.head.rotate_y + 0.4;
            self.right_arm.rotate_x = -FRAC_PI_2 + self.head.rotate_x;
            self.left_arm.rotate_x = -FRAC_PI_2 + self.head.rotate_x;
            self.right_arm.rotate_z += sway_z;
            self.left_arm.rotate_z -= sway_z;
            self.right_arm.rotate_x += sway_x;
            self.left_arm.rotate_x -= sway_x;
        }

        // Sync headwear and all 5 outer skin layers (ModelPlayer.java:104-110).
        self.headwear.copy_angles_from(&self.head);
        self.body_wear.copy_angles_from(&self.body);
        self.left_armwear.copy_angles_from(&self.left_arm);
        self.right_armwear.copy_angles_from(&self.right_arm);
        self.left_legwear.copy_angles_from(&self.left_leg);
        self.right_legwear.copy_angles_from(&self.right_leg);
    }

    /// Computes the world-space transform converting Minecraft Y-down model coordinates into
    /// Y-up world coordinates at `world_pos`, including `death_time` sideways tip-over up to `90°`
    /// and sneaking vertical offset.
    #[inline]
    #[must_use]
    pub fn world_transform(world_pos: [f32; 3], anim: &PlayerAnimState) -> Mat4 {
        let death_deg = death_tip_angle_deg(anim.death_time);
        if death_deg <= 0.0 && anim.sleeping_bed_yaw_deg.is_none() {
            // Closed-form fast path for living, awake players:
            // `T(pos) * Ry(180° - body_yaw) * S(-sc, -sc, sc) * T(0, y_off, 0)` — zero Mat4 multiplies!
            let (s, c) = fast_sin_cos_f32((180.0 - anim.body_yaw_deg).to_radians());
            let sc = PLAYER_RENDER_SCALE;
            let y_off = LIVING_ENTITY_Y_OFFSET
                + if anim.is_sneaking && !anim.is_riding {
                    0.2
                } else {
                    0.0
                };
            return Mat4::from_cols(
                glam::Vec4::new(-sc * c, 0.0, sc * s, 0.0),
                glam::Vec4::new(0.0, -sc, 0.0, 0.0),
                glam::Vec4::new(sc * s, 0.0, sc * c, 0.0),
                glam::Vec4::new(world_pos[0], world_pos[1] - sc * y_off, world_pos[2], 1.0),
            );
        }

        let mut transform = Mat4::from_translation(Vec3::from(world_pos));
        if let Some(bed_yaw_deg) = anim.sleeping_bed_yaw_deg
            && death_deg <= 0.0
        {
            // Exact vanilla `RenderPlayer.rotateCorpse` (`RenderPlayer.java:148-151`):
            // `rotate(bedOrientationInDegrees, Y) * rotate(90°, Z) * rotate(270°, Y)`.
            transform *= crate::box_mesh::fast_rot_y(bed_yaw_deg.to_radians())
                * crate::box_mesh::fast_rot_z(FRAC_PI_2)
                * crate::box_mesh::fast_rot_y(270.0_f32.to_radians());
        } else {
            transform *= crate::box_mesh::fast_rot_y((180.0 - anim.body_yaw_deg).to_radians());
            if death_deg > 0.0 {
                transform *= crate::box_mesh::fast_rot_z(death_deg.to_radians());
            }
        }

        transform *= Mat4::from_scale(Vec3::new(-1.0, -1.0, 1.0))
            * Mat4::from_scale(Vec3::splat(PLAYER_RENDER_SCALE))
            * Mat4::from_translation(Vec3::new(0.0, LIVING_ENTITY_Y_OFFSET, 0.0));

        if anim.is_sneaking && !anim.is_riding && anim.sleeping_bed_yaw_deg.is_none() {
            transform *= Mat4::from_translation(Vec3::new(0.0, 0.2, 0.0));
        }

        transform
    }

    /// Appends all 12 posed parts (7 core + 5 outer wear layers) to `vertices` and `indices`.
    pub fn append_mesh(
        &self,
        world_pos: [f32; 3],
        anim: &PlayerAnimState,
        vertices: &mut Vec<EntityVertex>,
        indices: &mut Vec<u32>,
    ) {
        let base_transform = Self::world_transform(world_pos, anim);
        let color = if anim.hurt_flash {
            HURT_FLASH_COLOR
        } else {
            DEFAULT_COLOR
        };

        if anim.head_only {
            // Exact vanilla `RenderPlayer.setModelVisibilities` (`RenderPlayer.java:57-60`):
            // Spectators render ONLY `bipedHead` + `bipedHeadwear` (both forced visible).
            vertices.reserve(2 * BOX_VERTEX_COUNT);
            indices.reserve(2 * BOX_INDEX_COUNT);
            self.head
                .append_mesh(base_transform, MODEL_SCALE, color, vertices, indices);
            self.headwear
                .append_mesh(base_transform, MODEL_SCALE, color, vertices, indices);
            return;
        }

        vertices.reserve(PLAYER_MODEL_VERTEX_COUNT);
        indices.reserve(PLAYER_MODEL_INDEX_COUNT);

        let hidden = anim.hidden_skin_parts;
        // Core 6 base parts are always visible; outer wear layers respect DW index 10 `EnumPlayerModelParts`:
        // bit 1 (0x02) = jacket, bit 2 (0x04) = left sleeve, bit 3 (0x08) = right sleeve,
        // bit 4 (0x10) = left pants, bit 5 (0x20) = right pants, bit 6 (0x40) = hat.
        for part in [
            &self.head,
            &self.body,
            &self.right_arm,
            &self.left_arm,
            &self.right_leg,
            &self.left_leg,
        ] {
            part.append_mesh(base_transform, MODEL_SCALE, color, vertices, indices);
        }
        if (hidden & 0x40) == 0 {
            self.headwear
                .append_mesh(base_transform, MODEL_SCALE, color, vertices, indices);
        }
        if (hidden & 0x02) == 0 {
            self.body_wear
                .append_mesh(base_transform, MODEL_SCALE, color, vertices, indices);
        }
        if (hidden & 0x04) == 0 {
            self.left_armwear
                .append_mesh(base_transform, MODEL_SCALE, color, vertices, indices);
        }
        if (hidden & 0x08) == 0 {
            self.right_armwear
                .append_mesh(base_transform, MODEL_SCALE, color, vertices, indices);
        }
        if (hidden & 0x10) == 0 {
            self.left_legwear
                .append_mesh(base_transform, MODEL_SCALE, color, vertices, indices);
        }
        if (hidden & 0x20) == 0 {
            self.right_legwear
                .append_mesh(base_transform, MODEL_SCALE, color, vertices, indices);
        }
    }

    /// Appends all visible posed player cuboids (2..=12 boxes) as compact 80-byte
    /// [`GpuEntityBoxInstance`] entries for single-draw GPU-instanced rendering.
    #[allow(clippy::too_many_arguments)]
    pub fn append_box_instances(
        &self,
        world_pos: [f32; 3],
        anim: &PlayerAnimState,
        upside_down_height: Option<f32>,
        color: [f32; 4],
        overlay: [f32; 4],
        bl: u8,
        sl: u8,
        tex_layer: u32,
        out: &mut Vec<GpuEntityBoxInstance>,
    ) {
        let mut base_transform = Self::world_transform(world_pos, anim);
        if let Some(h) = upside_down_height {
            base_transform =
                upside_down_world_matrix(world_pos, h, anim.body_yaw_deg) * base_transform;
        }
        let color_u32 = pack_rgba8_unorm(color);
        let overlay_u32 = pack_rgba8_unorm(overlay);

        if anim.head_only {
            out.reserve(2);
            let head_mat = self.head.world_matrix(base_transform, MODEL_SCALE);
            out.push(self.head.to_gpu_instance_from_world_mat(
                head_mat,
                MODEL_SCALE,
                64,
                64,
                color_u32,
                overlay_u32,
                bl,
                sl,
                0,
                tex_layer,
            ));
            out.push(self.headwear.to_gpu_instance_from_world_mat(
                head_mat,
                MODEL_SCALE,
                64,
                64,
                color_u32,
                overlay_u32,
                bl,
                sl,
                0,
                tex_layer,
            ));
            return;
        }

        out.reserve(PLAYER_MODEL_PART_COUNT);
        let hidden = anim.hidden_skin_parts;
        // Compute each limb transform ONCE and share between inner base part & outer wear layer
        // (`copy_angles_from` guarantees identical pivot + Euler rotation angles!).
        let head_m = self.head.world_matrix(base_transform, MODEL_SCALE);
        let body_m = self.body.world_matrix(base_transform, MODEL_SCALE);
        let rarm_m = self.right_arm.world_matrix(base_transform, MODEL_SCALE);
        let larm_m = self.left_arm.world_matrix(base_transform, MODEL_SCALE);
        let rleg_m = self.right_leg.world_matrix(base_transform, MODEL_SCALE);
        let lleg_m = self.left_leg.world_matrix(base_transform, MODEL_SCALE);

        for (part, mat) in [
            (&self.head, head_m),
            (&self.body, body_m),
            (&self.right_arm, rarm_m),
            (&self.left_arm, larm_m),
            (&self.right_leg, rleg_m),
            (&self.left_leg, lleg_m),
        ] {
            out.push(part.to_gpu_instance_from_world_mat(
                mat,
                MODEL_SCALE,
                64,
                64,
                color_u32,
                overlay_u32,
                bl,
                sl,
                0,
                tex_layer,
            ));
        }
        if (hidden & 0x40) == 0 {
            out.push(self.headwear.to_gpu_instance_from_world_mat(
                head_m,
                MODEL_SCALE,
                64,
                64,
                color_u32,
                overlay_u32,
                bl,
                sl,
                0,
                tex_layer,
            ));
        }
        if (hidden & 0x02) == 0 {
            out.push(self.body_wear.to_gpu_instance_from_world_mat(
                body_m,
                MODEL_SCALE,
                64,
                64,
                color_u32,
                overlay_u32,
                bl,
                sl,
                0,
                tex_layer,
            ));
        }
        if (hidden & 0x04) == 0 {
            out.push(self.left_armwear.to_gpu_instance_from_world_mat(
                larm_m,
                MODEL_SCALE,
                64,
                64,
                color_u32,
                overlay_u32,
                bl,
                sl,
                0,
                tex_layer,
            ));
        }
        if (hidden & 0x08) == 0 {
            out.push(self.right_armwear.to_gpu_instance_from_world_mat(
                rarm_m,
                MODEL_SCALE,
                64,
                64,
                color_u32,
                overlay_u32,
                bl,
                sl,
                0,
                tex_layer,
            ));
        }
        if (hidden & 0x10) == 0 {
            out.push(self.left_legwear.to_gpu_instance_from_world_mat(
                lleg_m,
                MODEL_SCALE,
                64,
                64,
                color_u32,
                overlay_u32,
                bl,
                sl,
                0,
                tex_layer,
            ));
        }
        if (hidden & 0x20) == 0 {
            out.push(self.right_legwear.to_gpu_instance_from_world_mat(
                rleg_m,
                MODEL_SCALE,
                64,
                64,
                color_u32,
                overlay_u32,
                bl,
                sl,
                0,
                tex_layer,
            ));
        }
    }
}

/// Precomputed world-space limb matrices for a posed `ModelPlayer` so both the 12 player body/wear
/// cuboids AND all non-enchanted worn armor pieces share a single trig + matrix pass!
#[derive(Clone, Copy, Debug)]
pub struct PlayerLimbMatrices {
    pub head: Mat4,
    pub body: Mat4,
    pub right_arm: Mat4,
    pub left_arm: Mat4,
    pub right_leg: Mat4,
    pub left_leg: Mat4,
    /// `ModelBiped` armor arms always pivot at `y = 2.0` (whereas Alex `slim_arms` pivot at `2.5`).
    pub armor_right_arm: Mat4,
    pub armor_left_arm: Mat4,
    /// `base.x_axis` from `ModelPlayer::world_transform` (reused for zero-trig slim-arm held-item pivot).
    pub base_x_axis: glam::Vec4,
    /// `base.y_axis` from `ModelPlayer::world_transform` (reused for zero-trig sneaking held-item offset).
    pub base_y_axis: glam::Vec4,
}

impl PlayerLimbMatrices {
    /// Computes the exact vanilla 1.8.9 `LayerHeldItem` right-hand matrix from an already-computed
    /// `right_arm` bone transform plus cached `base.x_axis` & `base.y_axis`.
    #[inline]
    #[must_use]
    pub fn held_item_layer_matrix_from_right_arm(
        right_arm: Mat4,
        base_x_axis: glam::Vec4,
        base_y_axis: glam::Vec4,
        is_slim: bool,
        is_sneaking: bool,
        is_riding: bool,
    ) -> Mat4 {
        let mut w = right_arm.w_axis;
        if is_slim {
            w += base_x_axis * MODEL_SCALE;
        }
        let sneak_active = is_sneaking && !is_riding;
        if sneak_active {
            w -= base_y_axis * 0.2;
        }
        let dy = if sneak_active {
            0.4375 + 0.203125
        } else {
            0.4375
        };
        w += right_arm.x_axis * -0.0625 + right_arm.y_axis * dy + right_arm.z_axis * 0.0625;
        Mat4::from_cols(right_arm.x_axis, right_arm.y_axis, right_arm.z_axis, w)
    }

    /// Computes the exact vanilla 1.8.9 `LayerHeldItem` right-hand matrix
    /// (`third_person_right_hand_transform_full(Player, ...) * Rx(-PI)`) directly from the
    /// already-computed `right_arm` bone transform in 3–5 vector FMAs — ZERO `ModelBiped`
    /// construction, ZERO trig, and ZERO `Mat4 * Mat4` multiplications!
    #[inline]
    #[must_use]
    pub fn held_item_layer_matrix(
        &self,
        is_slim: bool,
        is_sneaking: bool,
        is_riding: bool,
    ) -> Mat4 {
        Self::held_item_layer_matrix_from_right_arm(
            self.right_arm,
            self.base_x_axis,
            self.base_y_axis,
            is_slim,
            is_sneaking,
            is_riding,
        )
    }
}

/// Precomputed `age_in_ticks`-invariant player base transform and arm base angles so steady-pose
/// hub/PvP players can reuse all 8 static body/head/leg boxes + static armor boxes across frames
/// while recomputing ONLY the 2 breathing arms bit-for-bit as `partial_ticks` advances!
#[derive(Clone, Copy, Debug)]
pub struct CachedPlayerArmPose {
    pub base_x: glam::Vec4,
    pub base_y: glam::Vec4,
    pub base_z: glam::Vec4,
    pub r_arm_w: glam::Vec4,
    pub l_arm_w: glam::Vec4,
    pub armor_dy: glam::Vec4,
    pub rarm_base_rx: f32,
    pub larm_base_rx: f32,
    pub rarm_ry_sc: Option<(f32, f32)>,
    pub slim_arms: bool,
    pub hidden_skin_parts: u8,
    pub is_sneaking: bool,
    pub is_riding: bool,
    pub color_u32: u32,
    pub overlay_u32: u32,
    pub bl: u8,
    pub sl: u8,
    pub tex_layer: u32,
}

impl CachedPlayerArmPose {
    /// Precomputes the shared breathing sway `(sin(sway_z), cos(sway_z), sway_x)` for `age_in_ticks`
    /// so players sharing the same `age_ticks` reuse trig results with zero redundant calls.
    #[inline]
    #[must_use]
    pub fn compute_arm_sway(age_in_ticks: f32) -> (f32, f32, f32) {
        let sway_z = fast_cos_f32(age_in_ticks * 0.09) * 0.05 + 0.05;
        let sway_x = fast_sin_f32(age_in_ticks * 0.067) * 0.05;
        let (sz, cz) = if sway_z != 0.0 {
            fast_sin_cos_f32(sway_z)
        } else {
            (0.0, 1.0)
        };
        (sz, cz, sway_x)
    }

    /// Appends ONLY the 2–4 age-dependent arm/sleeve [`GpuEntityBoxInstance`]s (bit-identical to
    /// [`append_player_box_instances`]) and returns `(right_arm, armor_right_arm, armor_left_arm)`.
    #[inline]
    pub fn append_dynamic_arms(
        &self,
        age_in_ticks: f32,
        out: &mut Vec<GpuEntityBoxInstance>,
    ) -> (Mat4, Mat4, Mat4) {
        let (sz, cz, sway_x) = Self::compute_arm_sway(age_in_ticks);
        self.append_dynamic_arms_with_sway(sz, cz, sway_x, out)
    }

    /// Same as [`Self::append_dynamic_arms`], taking precomputed `(sz, cz, sway_x)` from
    /// [`Self::compute_arm_sway`].
    #[inline]
    pub fn append_dynamic_arms_with_sway(
        &self,
        sz: f32,
        cz: f32,
        sway_x: f32,
        out: &mut Vec<GpuEntityBoxInstance>,
    ) -> (Mat4, Mat4, Mat4) {
        let model = if self.slim_arms {
            &ALEX_PLAYER_TEMPLATE
        } else {
            &STEVE_PLAYER_TEMPLATE
        };
        let bx = self.base_x;
        let by = self.base_y;
        let bz = self.base_z;

        // Right arm: T(r_arm_w) * Rz(+sway_z) * Ry(rarm_base_ry) * Rx(rarm_base_rx + sway_x)
        let mut rx = bx * cz + by * sz;
        let mut ry = by * cz - bx * sz;
        let mut rz = bz;
        if let Some((sy, cy)) = self.rarm_ry_sc {
            let nx = rx * cy - rz * sy;
            let nz = rx * sy + rz * cy;
            rx = nx;
            rz = nz;
        }
        let r_ax = self.rarm_base_rx + sway_x;
        let (rsx, rcx) = if r_ax != 0.0 {
            fast_sin_cos_f32(r_ax)
        } else {
            (0.0, 1.0)
        };
        let nry = ry * rcx + rz * rsx;
        let nrz = rz * rcx - ry * rsx;
        ry = nry;
        rz = nrz;
        let right_arm = Mat4::from_cols(rx, ry, rz, self.r_arm_w);

        // Left arm: T(l_arm_w) * Rz(-sway_z) * Rx(larm_base_rx - sway_x)
        let lx = bx * cz - by * sz;
        let mut ly = by * cz + bx * sz;
        let mut lz = bz;
        let l_ax = self.larm_base_rx - sway_x;
        let (lsx, lcx) = if self.rarm_base_rx == 0.0 && self.larm_base_rx == 0.0 {
            (-rsx, rcx)
        } else if l_ax != 0.0 {
            fast_sin_cos_f32(l_ax)
        } else {
            (0.0, 1.0)
        };
        let nly = ly * lcx + lz * lsx;
        let nlz = lz * lcx - ly * lsx;
        ly = nly;
        lz = nlz;
        let left_arm = Mat4::from_cols(lx, ly, lz, self.l_arm_w);

        let (armor_right_arm, armor_left_arm) = if self.slim_arms {
            (
                Mat4::from_cols(
                    right_arm.x_axis,
                    right_arm.y_axis,
                    right_arm.z_axis,
                    right_arm.w_axis + self.armor_dy,
                ),
                Mat4::from_cols(
                    left_arm.x_axis,
                    left_arm.y_axis,
                    left_arm.z_axis,
                    left_arm.w_axis + self.armor_dy,
                ),
            )
        } else {
            (right_arm, left_arm)
        };
        let r_inst = model.right_arm.to_gpu_instance_from_world_mat(
            right_arm, MODEL_SCALE, 64, 64, self.color_u32, self.overlay_u32, self.bl, self.sl, 0, self.tex_layer,
        );
        let l_inst = model.left_arm.to_gpu_instance_from_world_mat(
            left_arm, MODEL_SCALE, 64, 64, self.color_u32, self.overlay_u32, self.bl, self.sl, 0, self.tex_layer,
        );
        if (self.hidden_skin_parts & 0x0C) == 0 {
            let lw_inst = model.left_armwear.to_gpu_instance_from_world_mat(
                left_arm, MODEL_SCALE, 64, 64, self.color_u32, self.overlay_u32, self.bl, self.sl, 0, self.tex_layer,
            );
            let rw_inst = model.right_armwear.to_gpu_instance_from_world_mat(
                right_arm, MODEL_SCALE, 64, 64, self.color_u32, self.overlay_u32, self.bl, self.sl, 0, self.tex_layer,
            );
            out.extend_from_slice(&[r_inst, l_inst, lw_inst, rw_inst]);
        } else {
            out.reserve(4);
            out.push(r_inst);
            out.push(l_inst);
            if (self.hidden_skin_parts & 0x04) == 0 {
                out.push(model.left_armwear.to_gpu_instance_from_world_mat(
                    left_arm, MODEL_SCALE, 64, 64, self.color_u32, self.overlay_u32, self.bl, self.sl, 0, self.tex_layer,
                ));
            }
            if (self.hidden_skin_parts & 0x08) == 0 {
                out.push(model.right_armwear.to_gpu_instance_from_world_mat(
                    right_arm, MODEL_SCALE, 64, 64, self.color_u32, self.overlay_u32, self.bl, self.sl, 0, self.tex_layer,
                ));
            }
        }
        (right_arm, armor_right_arm, armor_left_arm)
    }

    #[inline]
    #[must_use]
    pub fn held_item_layer_matrix(&self, right_arm: Mat4) -> Mat4 {
        PlayerLimbMatrices::held_item_layer_matrix_from_right_arm(
            right_arm,
            self.base_x,
            self.base_y,
            self.slim_arms,
            self.is_sneaking,
            self.is_riding,
        )
    }
}

/// Builds ONLY the `age_in_ticks`-invariant player body/head/leg boxes (`head`, `body`, `rleg`,
/// `lleg` + outer wear layers) for a non-swinging, non-aiming, non-upside-down alive player,
/// returning `(head, body, right_leg, left_leg)` plus [`CachedPlayerArmPose`] so steady-pose
/// players cache 100% of static body + static armor boxes across frames!
#[allow(clippy::too_many_arguments)]
pub fn append_player_static_boxes_and_arm_pose(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    color: [f32; 4],
    overlay: [f32; 4],
    bl: u8,
    sl: u8,
    tex_layer: u32,
    out_static: &mut Vec<GpuEntityBoxInstance>,
) -> ([Mat4; 4], CachedPlayerArmPose) {
    let model = if anim.slim_arms {
        &ALEX_PLAYER_TEMPLATE
    } else {
        &STEVE_PLAYER_TEMPLATE
    };
    let head_ry = wrap_degrees(anim.head_yaw_deg - anim.body_yaw_deg).to_radians();
    let head_rx = anim.head_pitch_deg.to_radians();
    let arm_pivot_y = if anim.slim_arms { 2.5 } else { 2.0 };
    let swing_amp = anim.limb_swing_amount;
    let (arm_swing, leg_swing) = if swing_amp != 0.0 {
        let cos_phase = fast_cos_f32(anim.limb_swing * 0.6662);
        (cos_phase * swing_amp, cos_phase * 1.4 * swing_amp)
    } else {
        (0.0, 0.0)
    };
    let mut rarm_base_rx = -arm_swing;
    let mut larm_base_rx = arm_swing;
    let mut rarm_base_ry = 0.0f32;
    let mut rleg_rx = leg_swing;
    let mut lleg_rx = -leg_swing;
    let mut rleg_ry = 0.0f32;
    let mut lleg_ry = 0.0f32;
    if anim.is_riding {
        rarm_base_rx += -FRAC_PI_5;
        larm_base_rx += -FRAC_PI_5;
        rleg_rx = -FRAC_PI_5 * 2.0;
        lleg_rx = -FRAC_PI_5 * 2.0;
        rleg_ry = FRAC_PI_10;
        lleg_ry = -FRAC_PI_10;
    }
    match anim.held_item_right {
        1 => {
            rarm_base_rx = rarm_base_rx * 0.5 - FRAC_PI_10;
        }
        3 => {
            rarm_base_rx = rarm_base_rx * 0.5 - FRAC_PI_10 * 3.0;
            rarm_base_ry = -FRAC_PI_6;
        }
        _ => {}
    }
    let (body_rx, head_piv_y, leg_piv_y, leg_piv_z) = if anim.is_sneaking && !anim.is_riding {
        rarm_base_rx += 0.4;
        larm_base_rx += 0.4;
        (0.5f32, 1.0f32, 9.0f32, 4.0f32)
    } else {
        (0.0f32, 0.0f32, 12.0f32, 0.1f32)
    };
    let base = ModelPlayer::world_transform(world_pos, anim);
    let head = ModelBoxPart::world_matrix_from_pose(
        base, MODEL_SCALE, [0.0, head_piv_y, 0.0], head_rx, head_ry, 0.0,
    );
    let body = ModelBoxPart::world_matrix_from_pose(
        base, MODEL_SCALE, [0.0, 0.0, 0.0], body_rx, 0.0, 0.0,
    );
    let right_leg = ModelBoxPart::world_matrix_from_pose(
        base, MODEL_SCALE, [-1.9, leg_piv_y, leg_piv_z], rleg_rx, rleg_ry, 0.0,
    );
    let left_leg = ModelBoxPart::world_matrix_from_pose(
        base, MODEL_SCALE, [1.9, leg_piv_y, leg_piv_z], lleg_rx, lleg_ry, 0.0,
    );
    let color_u32 = pack_rgba8_unorm(color);
    let overlay_u32 = pack_rgba8_unorm(overlay);
    let hidden = anim.hidden_skin_parts;
    out_static.reserve(8);
    out_static.extend_from_slice(&[
        model.head.to_gpu_instance_from_world_mat(
            head, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer,
        ),
        model.body.to_gpu_instance_from_world_mat(
            body, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer,
        ),
        model.right_leg.to_gpu_instance_from_world_mat(
            right_leg, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer,
        ),
        model.left_leg.to_gpu_instance_from_world_mat(
            left_leg, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer,
        ),
    ]);
    if (hidden & 0x40) == 0 {
        out_static.push(model.headwear.to_gpu_instance_from_world_mat(
            head, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer,
        ));
    }
    if (hidden & 0x02) == 0 {
        out_static.push(model.body_wear.to_gpu_instance_from_world_mat(
            body, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer,
        ));
    }
    if (hidden & 0x10) == 0 {
        out_static.push(model.left_legwear.to_gpu_instance_from_world_mat(
            left_leg, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer,
        ));
    }
    if (hidden & 0x20) == 0 {
        out_static.push(model.right_legwear.to_gpu_instance_from_world_mat(
            right_leg, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer,
        ));
    }
    let r_arm_w = base.w_axis
        + base.x_axis * (-5.0 * MODEL_SCALE)
        + base.y_axis * (arm_pivot_y * MODEL_SCALE);
    let l_arm_w = base.w_axis
        + base.x_axis * (5.0 * MODEL_SCALE)
        + base.y_axis * (arm_pivot_y * MODEL_SCALE);
    let armor_dy = if anim.slim_arms {
        base.y_axis * (-0.5 * MODEL_SCALE)
    } else {
        glam::Vec4::ZERO
    };
    let rarm_ry_sc = if rarm_base_ry != 0.0 {
        Some(fast_sin_cos_f32(rarm_base_ry))
    } else {
        None
    };
    let arm_pose = CachedPlayerArmPose {
        base_x: base.x_axis,
        base_y: base.y_axis,
        base_z: base.z_axis,
        r_arm_w,
        l_arm_w,
        armor_dy,
        rarm_base_rx,
        larm_base_rx,
        rarm_ry_sc,
        slim_arms: anim.slim_arms,
        hidden_skin_parts: hidden,
        is_sneaking: anim.is_sneaking,
        is_riding: anim.is_riding,
        color_u32,
        overlay_u32,
        bl,
        sl,
        tex_layer,
    };
    ([head, body, right_leg, left_leg], arm_pose)
}

impl ModelPlayer {
    /// Computes all 6 limb world matrices ONCE (plus slim-arm armor pivot adjustment) for reuse
    /// across player body, outer wear layers, and all worn armor slots.
    #[inline]
    #[must_use]
    pub fn compute_limb_matrices(
        &self,
        world_pos: [f32; 3],
        anim: &PlayerAnimState,
        upside_down_height: Option<f32>,
    ) -> PlayerLimbMatrices {
        let mut base = Self::world_transform(world_pos, anim);
        if let Some(h) = upside_down_height {
            base = upside_down_world_matrix(world_pos, h, anim.body_yaw_deg) * base;
        }
        let head = self.head.world_matrix(base, MODEL_SCALE);
        let body = self.body.world_matrix(base, MODEL_SCALE);
        let right_arm = self.right_arm.world_matrix(base, MODEL_SCALE);
        let left_arm = self.left_arm.world_matrix(base, MODEL_SCALE);
        let right_leg = self.right_leg.world_matrix(base, MODEL_SCALE);
        let left_leg = self.left_leg.world_matrix(base, MODEL_SCALE);
        let (armor_right_arm, armor_left_arm) = if self.slim_arms {
            // Exact difference between Alex arm pivot `y=2.5` and `ModelBiped` armor pivot `y=2.0`:
            // shift only `w_axis` along `-0.5 * MODEL_SCALE * base.y_axis` (rotation axes unchanged!).
            let dy = base.y_axis * (-0.5 * MODEL_SCALE);
            (
                Mat4::from_cols(
                    right_arm.x_axis,
                    right_arm.y_axis,
                    right_arm.z_axis,
                    right_arm.w_axis + dy,
                ),
                Mat4::from_cols(
                    left_arm.x_axis,
                    left_arm.y_axis,
                    left_arm.z_axis,
                    left_arm.w_axis + dy,
                ),
            )
        } else {
            (right_arm, left_arm)
        };
        PlayerLimbMatrices {
            head,
            body,
            right_arm,
            left_arm,
            right_leg,
            left_leg,
            armor_right_arm,
            armor_left_arm,
            base_x_axis: base.x_axis,
            base_y_axis: base.y_axis,
        }
    }

    /// Emits all visible player body & outer wear boxes from precomputed [`PlayerLimbMatrices`].
    #[allow(clippy::too_many_arguments)]
    #[inline]
    pub fn append_box_instances_from_limbs(
        &self,
        limbs: &PlayerLimbMatrices,
        anim: &PlayerAnimState,
        color: [f32; 4],
        overlay: [f32; 4],
        bl: u8,
        sl: u8,
        tex_layer: u32,
        out: &mut Vec<GpuEntityBoxInstance>,
    ) {
        let color_u32 = pack_rgba8_unorm(color);
        let overlay_u32 = pack_rgba8_unorm(overlay);

        if anim.head_only {
            out.reserve(2);
            out.push(self.head.to_gpu_instance_from_world_mat(
                limbs.head,
                MODEL_SCALE,
                64,
                64,
                color_u32,
                overlay_u32,
                bl,
                sl,
                0,
                tex_layer,
            ));
            out.push(self.headwear.to_gpu_instance_from_world_mat(
                limbs.head,
                MODEL_SCALE,
                64,
                64,
                color_u32,
                overlay_u32,
                bl,
                sl,
                0,
                tex_layer,
            ));
            return;
        }

        let hidden = anim.hidden_skin_parts;
        if hidden == 0 {
            out.extend_from_slice(&[
                self.head.to_gpu_instance_from_world_mat(
                    limbs.head, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer,
                ),
                self.body.to_gpu_instance_from_world_mat(
                    limbs.body, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer,
                ),
                self.right_arm.to_gpu_instance_from_world_mat(
                    limbs.right_arm, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer,
                ),
                self.left_arm.to_gpu_instance_from_world_mat(
                    limbs.left_arm, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer,
                ),
                self.right_leg.to_gpu_instance_from_world_mat(
                    limbs.right_leg, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer,
                ),
                self.left_leg.to_gpu_instance_from_world_mat(
                    limbs.left_leg, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer,
                ),
                self.headwear.to_gpu_instance_from_world_mat(
                    limbs.head, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer,
                ),
                self.body_wear.to_gpu_instance_from_world_mat(
                    limbs.body, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer,
                ),
                self.left_armwear.to_gpu_instance_from_world_mat(
                    limbs.left_arm, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer,
                ),
                self.right_armwear.to_gpu_instance_from_world_mat(
                    limbs.right_arm, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer,
                ),
                self.left_legwear.to_gpu_instance_from_world_mat(
                    limbs.left_leg, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer,
                ),
                self.right_legwear.to_gpu_instance_from_world_mat(
                    limbs.right_leg, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer,
                ),
            ]);
            return;
        }
        out.reserve(PLAYER_MODEL_PART_COUNT);
        out.extend_from_slice(&[
            self.head.to_gpu_instance_from_world_mat(
                limbs.head, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer,
            ),
            self.body.to_gpu_instance_from_world_mat(
                limbs.body, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer,
            ),
            self.right_arm.to_gpu_instance_from_world_mat(
                limbs.right_arm, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer,
            ),
            self.left_arm.to_gpu_instance_from_world_mat(
                limbs.left_arm, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer,
            ),
            self.right_leg.to_gpu_instance_from_world_mat(
                limbs.right_leg, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer,
            ),
            self.left_leg.to_gpu_instance_from_world_mat(
                limbs.left_leg, MODEL_SCALE, 64, 64, color_u32, overlay_u32, bl, sl, 0, tex_layer,
            ),
        ]);
        if (hidden & 0x40) == 0 {
            out.push(self.headwear.to_gpu_instance_from_world_mat(
                limbs.head,
                MODEL_SCALE,
                64,
                64,
                color_u32,
                overlay_u32,
                bl,
                sl,
                0,
                tex_layer,
            ));
        }
        if (hidden & 0x02) == 0 {
            out.push(self.body_wear.to_gpu_instance_from_world_mat(
                limbs.body,
                MODEL_SCALE,
                64,
                64,
                color_u32,
                overlay_u32,
                bl,
                sl,
                0,
                tex_layer,
            ));
        }
        if (hidden & 0x04) == 0 {
            out.push(self.left_armwear.to_gpu_instance_from_world_mat(
                limbs.left_arm,
                MODEL_SCALE,
                64,
                64,
                color_u32,
                overlay_u32,
                bl,
                sl,
                0,
                tex_layer,
            ));
        }
        if (hidden & 0x08) == 0 {
            out.push(self.right_armwear.to_gpu_instance_from_world_mat(
                limbs.right_arm,
                MODEL_SCALE,
                64,
                64,
                color_u32,
                overlay_u32,
                bl,
                sl,
                0,
                tex_layer,
            ));
        }
        if (hidden & 0x10) == 0 {
            out.push(self.left_legwear.to_gpu_instance_from_world_mat(
                limbs.left_leg,
                MODEL_SCALE,
                64,
                64,
                color_u32,
                overlay_u32,
                bl,
                sl,
                0,
                tex_layer,
            ));
        }
        if (hidden & 0x20) == 0 {
            out.push(self.right_legwear.to_gpu_instance_from_world_mat(
                limbs.right_leg,
                MODEL_SCALE,
                64,
                64,
                color_u32,
                overlay_u32,
                bl,
                sl,
                0,
                tex_layer,
            ));
        }
    }
}

static STEVE_PLAYER_TEMPLATE: ModelPlayer = ModelPlayer::new(false);
static ALEX_PLAYER_TEMPLATE: ModelPlayer = ModelPlayer::new(true);

/// Builds and appends a full Minecraft 1.8.9 `ModelPlayer` as compact [`GpuEntityBoxInstance`]
/// entries (matching [`build_player_mesh`] + Dinnerbone/Grumm upside-down flip 100% 1-to-1),
/// returning the precomputed [`PlayerLimbMatrices`] so worn armor pieces can reuse the exact same
/// 6 limb transforms with zero redundant trig, zero `ModelPlayer` stack construction, and zero
/// `copy_angles_from` copies!
#[allow(clippy::too_many_arguments)]
pub fn append_player_box_instances(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    upside_down_height: Option<f32>,
    color: [f32; 4],
    overlay: [f32; 4],
    bl: u8,
    sl: u8,
    tex_layer: u32,
    out: &mut Vec<GpuEntityBoxInstance>,
) -> PlayerLimbMatrices {
    let model = if anim.slim_arms {
        &ALEX_PLAYER_TEMPLATE
    } else {
        &STEVE_PLAYER_TEMPLATE
    };
    let head_ry = wrap_degrees(anim.head_yaw_deg - anim.body_yaw_deg).to_radians();
    let head_rx = anim.head_pitch_deg.to_radians();
    let arm_pivot_y = if anim.slim_arms { 2.5 } else { 2.0 };

    let swing_amp = anim.limb_swing_amount;
    let (arm_swing, leg_swing) = if swing_amp != 0.0 {
        let cos_phase = fast_cos_f32(anim.limb_swing * 0.6662);
        (cos_phase * swing_amp, cos_phase * 1.4 * swing_amp)
    } else {
        (0.0, 0.0)
    };
    let mut rarm_rx = -arm_swing;
    let mut larm_rx = arm_swing;
    let mut rarm_ry = 0.0f32;
    let mut larm_ry = 0.0f32;
    let mut rarm_rz = 0.0f32;
    let mut larm_rz = 0.0f32;

    let mut rleg_rx = leg_swing;
    let mut lleg_rx = -leg_swing;
    let mut rleg_ry = 0.0f32;
    let mut lleg_ry = 0.0f32;

    if anim.is_riding {
        rarm_rx += -FRAC_PI_5;
        larm_rx += -FRAC_PI_5;
        rleg_rx = -FRAC_PI_5 * 2.0;
        lleg_rx = -FRAC_PI_5 * 2.0;
        rleg_ry = FRAC_PI_10;
        lleg_ry = -FRAC_PI_10;
    }

    match anim.held_item_right {
        1 => {
            rarm_rx = rarm_rx * 0.5 - FRAC_PI_10;
        }
        3 => {
            rarm_rx = rarm_rx * 0.5 - FRAC_PI_10 * 3.0;
            rarm_ry = -FRAC_PI_6;
        }
        _ => {}
    }

    let mut body_ry = 0.0f32;
    let mut rarm_piv = [-5.0f32, arm_pivot_y, 0.0];
    let mut larm_piv = [5.0f32, arm_pivot_y, 0.0];
    if anim.swing_progress > 0.0 {
        let swing = anim.swing_progress.clamp(0.0, 1.0);
        body_ry = fast_sin_f32(swing.sqrt() * PI * 2.0) * 0.2;
        let (sin_body, cos_body) = fast_sin_cos_f32(body_ry);
        rarm_piv[2] = sin_body * 5.0;
        rarm_piv[0] = -cos_body * 5.0;
        larm_piv[2] = -sin_body * 5.0;
        larm_piv[0] = cos_body * 5.0;

        rarm_ry += body_ry;
        larm_ry += body_ry;
        larm_rx += body_ry;

        let mut f = 1.0 - swing;
        f *= f;
        f *= f;
        f = 1.0 - f;
        let f1 = fast_sin_f32(f * PI);
        let sin_swing_pi = fast_sin_f32(swing * PI);
        let f2 = sin_swing_pi * -(head_rx - 0.7) * 0.75;
        rarm_rx -= f1 * 1.2 + f2;
        rarm_ry += body_ry * 2.0;
        rarm_rz += sin_swing_pi * -0.4;
    }

    let (body_rx, head_piv_y, leg_piv_y, leg_piv_z) = if anim.is_sneaking && !anim.is_riding {
        rarm_rx += 0.4;
        larm_rx += 0.4;
        (0.5f32, 1.0f32, 9.0f32, 4.0f32)
    } else {
        (0.0f32, 0.0f32, 12.0f32, 0.1f32)
    };

    let sway_z = fast_cos_f32(anim.age_in_ticks * 0.09) * 0.05 + 0.05;
    let sway_x = fast_sin_f32(anim.age_in_ticks * 0.067) * 0.05;
    if anim.aiming_bow || anim.aimed_bow {
        rarm_rz = sway_z;
        larm_rz = -sway_z;
        rarm_ry = -0.1 + head_ry;
        larm_ry = 0.1 + head_ry + 0.4;
        rarm_rx = -FRAC_PI_2 + head_rx + sway_x;
        larm_rx = -FRAC_PI_2 + head_rx - sway_x;
    } else {
        rarm_rz += sway_z;
        larm_rz -= sway_z;
        rarm_rx += sway_x;
        larm_rx -= sway_x;
    }

    let mut base = ModelPlayer::world_transform(world_pos, anim);
    if let Some(h) = upside_down_height {
        base = upside_down_world_matrix(world_pos, h, anim.body_yaw_deg) * base;
    }
    let head = ModelBoxPart::world_matrix_from_pose(
        base,
        MODEL_SCALE,
        [0.0, head_piv_y, 0.0],
        head_rx,
        head_ry,
        0.0,
    );
    let body = ModelBoxPart::world_matrix_from_pose(
        base,
        MODEL_SCALE,
        [0.0, 0.0, 0.0],
        body_rx,
        body_ry,
        0.0,
    );
    let right_arm = ModelBoxPart::world_matrix_from_pose(
        base,
        MODEL_SCALE,
        rarm_piv,
        rarm_rx,
        rarm_ry,
        rarm_rz,
    );
    let left_arm = ModelBoxPart::world_matrix_from_pose(
        base,
        MODEL_SCALE,
        larm_piv,
        larm_rx,
        larm_ry,
        larm_rz,
    );
    let right_leg = ModelBoxPart::world_matrix_from_pose(
        base,
        MODEL_SCALE,
        [-1.9, leg_piv_y, leg_piv_z],
        rleg_rx,
        rleg_ry,
        0.0,
    );
    let left_leg = ModelBoxPart::world_matrix_from_pose(
        base,
        MODEL_SCALE,
        [1.9, leg_piv_y, leg_piv_z],
        lleg_rx,
        lleg_ry,
        0.0,
    );
    let (armor_right_arm, armor_left_arm) = if anim.slim_arms {
        let dy = base.y_axis * (-0.5 * MODEL_SCALE);
        (
            Mat4::from_cols(
                right_arm.x_axis,
                right_arm.y_axis,
                right_arm.z_axis,
                right_arm.w_axis + dy,
            ),
            Mat4::from_cols(
                left_arm.x_axis,
                left_arm.y_axis,
                left_arm.z_axis,
                left_arm.w_axis + dy,
            ),
        )
    } else {
        (right_arm, left_arm)
    };
    let limbs = PlayerLimbMatrices {
        head,
        body,
        right_arm,
        left_arm,
        right_leg,
        left_leg,
        armor_right_arm,
        armor_left_arm,
        base_x_axis: base.x_axis,
        base_y_axis: base.y_axis,
    };
    model.append_box_instances_from_limbs(&limbs, anim, color, overlay, bl, sl, tex_layer, out);
    limbs
}

/// Builds and appends a full 12-part Minecraft 1.8.9 `ModelPlayer` mesh (including all 5 outer
/// skin layers, Alex slim arms when `anim.slim_arms` is `true`, riding pose, bow aiming, and
/// `death_time` 90° tip-over) at `world_pos`.
///
/// Expects `world_pos` to be the entity's vanilla `posX/posY/posZ` (which already includes
/// `EntityPlayer.getYOffset() = -0.35` from `Entity.updateRiderPosition` / `vehicle_mounted_offset`
/// when riding). For callers supplying a raw vehicle seat coordinate without `-0.35`, use
/// [`build_player_mesh_seated`] or [`player_riding_world_pos`].
pub fn build_player_mesh(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let mut model = ModelPlayer::new(anim.slim_arms);
    model.set_rotation_angles(anim);
    model.append_mesh(world_pos, anim, vertices, indices);
}

/// Computes exact vanilla 1.8.9 seated player `world_pos` from `vehicle_pos` and
/// `vehicle_mounted_y_offset` (`0.0` Minecart, `-0.3` Boat, `height * 0.75` Horse/Pig,
/// `height * 0.5` Spider) plus [`PLAYER_RIDING_Y_OFFSET`] (`-0.35`).
#[cfg(test)]
#[inline]
#[must_use]
const fn player_riding_world_pos(
    vehicle_pos: [f32; 3],
    vehicle_mounted_y_offset: f32,
) -> [f32; 3] {
    [
        vehicle_pos[0],
        vehicle_pos[1] + vehicle_mounted_y_offset + PLAYER_RIDING_Y_OFFSET,
        vehicle_pos[2],
    ]
}

/// Builds and appends a full 12-part `ModelPlayer` mesh at `seat_world_pos`, automatically
/// applying [`PLAYER_RIDING_Y_OFFSET`] (`-0.35` blocks) when `anim.is_riding` is `true` so Steve
/// sits inside the minecart/boat/horse instead of floating above the seat.
#[cfg(test)]
fn build_player_mesh_seated(
    seat_world_pos: [f32; 3],
    anim: &PlayerAnimState,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let pos = if anim.is_riding {
        [
            seat_world_pos[0],
            seat_world_pos[1] + PLAYER_RIDING_Y_OFFSET,
            seat_world_pos[2],
        ]
    } else {
        seat_world_pos
    };
    build_player_mesh(pos, anim, vertices, indices);
}

/// Builds and appends the vanilla 1.8.9 `ModelPlayer.bipedCape` cuboid (`10×16×1` on a `64×32`
/// cape texture sheet) positioned on the player's back with velocity lift (`velocity_tilt_deg`),
/// sideways sway (`sway_deg`), sneaking offset, and death tip-over.
pub fn build_cape_mesh(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    velocity_tilt_deg: f32,
    sway_deg: f32,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let mut base = Mat4::from_translation(Vec3::from(world_pos))
        * crate::box_mesh::fast_rot_y((180.0 - anim.body_yaw_deg).to_radians());

    let death_deg = death_tip_angle_deg(anim.death_time);
    if death_deg > 0.0 {
        base *= crate::box_mesh::fast_rot_z(death_deg.to_radians());
    }

    base *= Mat4::from_scale(Vec3::new(-1.0, -1.0, 1.0))
        * Mat4::from_scale(Vec3::splat(PLAYER_RENDER_SCALE))
        * Mat4::from_translation(Vec3::new(0.0, LIVING_ENTITY_Y_OFFSET, 0.0));

    let sneak_lift_deg = if anim.is_sneaking { 25.0 } else { 0.0 };
    let x_rot_deg = 6.0 + velocity_tilt_deg.clamp(0.0, 75.0) + sneak_lift_deg;
    let z_rot_deg = sway_deg * 0.5;
    let y_rot_deg = -sway_deg * 0.5;

    // LayerCape.java:21-48: translate(0, 0, 0.125), rotate X/Z/Y, rotate 180° Y.
    let cape_transform = base
        * Mat4::from_translation(Vec3::new(0.0, 0.0, 0.125))
        * crate::box_mesh::fast_rot_x(x_rot_deg.to_radians())
        * crate::box_mesh::fast_rot_z(z_rot_deg.to_radians())
        * crate::box_mesh::fast_rot_y((y_rot_deg + 180.0).to_radians());

    // ModelPlayer.java:21-23, 110-114: 10x16x1 on 64x32 sheet.
    let pivot_y = if anim.is_sneaking { 2.0 } else { 0.0 };
    let cape_box = ModelBoxPart::new(
        0,
        0,
        [-5.0, 0.0, -1.0],
        [10, 16, 1],
        0.0,
        [0.0, pivot_y, 0.0],
    )
    .with_texture_size(PLAYER_CAPE_TEX_WIDTH, PLAYER_CAPE_TEX_HEIGHT);

    let color = if anim.hurt_flash {
        HURT_FLASH_COLOR
    } else {
        DEFAULT_COLOR
    };

    vertices.reserve(PLAYER_CAPE_VERTEX_COUNT);
    indices.reserve(PLAYER_CAPE_INDEX_COUNT);
    cape_box.append_mesh(cape_transform, MODEL_SCALE, color, vertices, indices);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_valid_cuboids(label: &str, verts: &[EntityVertex], indices: &[u32]) {
        assert!(!verts.is_empty(), "{label}: empty vertices");
        assert_eq!(verts.len() % BOX_VERTEX_COUNT, 0);
        assert_eq!(indices.len() % BOX_INDEX_COUNT, 0);
        for &idx in indices {
            assert!((idx as usize) < verts.len());
        }
        for v in verts {
            assert!(v.pos.iter().all(|c| c.is_finite()));
            assert!(v.uv.iter().all(|c| c.is_finite() && (0.0..=1.0).contains(c)));
            assert!((Vec3::from(v.normal).length() - 1.0).abs() < 1e-4);
        }
        for box_verts in verts.chunks_exact(BOX_VERTEX_COUNT) {
            let center = box_verts.iter().map(|v| Vec3::from(v.pos)).sum::<Vec3>()
                / (BOX_VERTEX_COUNT as f32);
            for face in 0..6 {
                let q = &box_verts[face * 4..(face + 1) * 4];
                let fc = (Vec3::from(q[0].pos)
                    + Vec3::from(q[1].pos)
                    + Vec3::from(q[2].pos)
                    + Vec3::from(q[3].pos))
                    * 0.25;
                assert!(
                    Vec3::from(q[0].normal).dot(fc - center) > 0.0,
                    "{label}: face {face} normal points inward"
                );
            }
        }
    }

    #[test]
    fn all_five_outer_skin_layers_match_vanilla_uvs_sizes_and_inflation() {
        let steve = ModelPlayer::new(false);
        assert_eq!((steve.body_wear.tex_u, steve.body_wear.tex_v), (16, 32));
        assert_eq!(steve.body_wear.size, [8, 12, 4]);
        assert!((steve.body_wear.inflate - 0.25).abs() < 1e-6);

        assert_eq!((steve.left_armwear.tex_u, steve.left_armwear.tex_v), (48, 48));
        assert_eq!(steve.left_armwear.size, [4, 12, 4]);
        assert!((steve.left_armwear.inflate - 0.25).abs() < 1e-6);

        assert_eq!((steve.right_armwear.tex_u, steve.right_armwear.tex_v), (40, 32));
        assert_eq!(steve.right_armwear.size, [4, 12, 4]);
        assert!((steve.right_armwear.inflate - 0.25).abs() < 1e-6);

        assert_eq!((steve.left_legwear.tex_u, steve.left_legwear.tex_v), (0, 48));
        assert_eq!(steve.left_legwear.size, [4, 12, 4]);
        assert!((steve.left_legwear.inflate - 0.25).abs() < 1e-6);

        assert_eq!((steve.right_legwear.tex_u, steve.right_legwear.tex_v), (0, 32));
        assert_eq!(steve.right_legwear.size, [4, 12, 4]);
        assert!((steve.right_legwear.inflate - 0.25).abs() < 1e-6);

        // Alex slim arms use 3x12x4 arms and armwear with 2.5px vertical pivot.
        let alex = ModelPlayer::new(true);
        assert_eq!(alex.left_arm.size, [3, 12, 4]);
        assert_eq!(alex.right_arm.size, [3, 12, 4]);
        assert_eq!(alex.left_armwear.size, [3, 12, 4]);
        assert_eq!(alex.right_armwear.size, [3, 12, 4]);
        assert!((alex.left_armwear.pivot[1] - 2.5).abs() < 1e-6);

        let mut verts = Vec::new();
        let mut indices = Vec::new();
        build_player_mesh([0.0, 64.0, 0.0], &PlayerAnimState::default(), &mut verts, &mut indices);
        assert_eq!(verts.len(), PLAYER_MODEL_VERTEX_COUNT);
        assert_eq!(indices.len(), PLAYER_MODEL_INDEX_COUNT);
        assert_valid_cuboids("SteveModelPlayer", &verts, &indices);

        verts.clear();
        indices.clear();
        let alex_anim = PlayerAnimState {
            slim_arms: true,
            ..Default::default()
        };
        build_player_mesh([0.0, 64.0, 0.0], &alex_anim, &mut verts, &mut indices);
        assert_eq!(verts.len(), PLAYER_MODEL_VERTEX_COUNT);
        assert_valid_cuboids("AlexModelPlayer", &verts, &indices);
    }

    #[test]
    fn riding_bow_aim_and_death_tip_over_poses_work_correctly() {
        // Riding raises legs forward and angles them outward.
        let riding = PlayerAnimState {
            is_riding: true,
            ..Default::default()
        };
        let mut m_ride = ModelPlayer::new(false);
        m_ride.set_rotation_angles(&riding);
        assert!((m_ride.right_leg.rotate_x - (-FRAC_PI_5 * 2.0)).abs() < 1e-5);
        assert!((m_ride.left_leg.rotate_x - (-FRAC_PI_5 * 2.0)).abs() < 1e-5);
        assert!((m_ride.right_leg.rotate_y - FRAC_PI_10).abs() < 1e-5);
        assert!((m_ride.left_leg.rotate_y - (-FRAC_PI_10)).abs() < 1e-5);
        // Outer legwear mirrors inner leg angles identically.
        assert_eq!(m_ride.right_legwear.rotate_x, m_ride.right_leg.rotate_x);
        assert_eq!(m_ride.left_legwear.rotate_y, m_ride.left_leg.rotate_y);

        // build_player_mesh_seated lowers seated player by exact PLAYER_RIDING_Y_OFFSET (-0.35).
        let mut v_raw = Vec::new();
        let mut i_raw = Vec::new();
        build_player_mesh([0.0, 64.0, 0.0], &riding, &mut v_raw, &mut i_raw);
        let mut v_seated = Vec::new();
        let mut i_seated = Vec::new();
        build_player_mesh_seated([0.0, 64.0, 0.0], &riding, &mut v_seated, &mut i_seated);
        assert_valid_cuboids("SeatedModelPlayer", &v_seated, &i_seated);
        assert!(((v_seated[0].pos[1] - v_raw[0].pos[1]) - PLAYER_RIDING_Y_OFFSET).abs() < 1e-5);
        assert_eq!(
            player_riding_world_pos([1.0, 64.0, 2.0], 0.0),
            [1.0, 64.0 + PLAYER_RIDING_Y_OFFSET, 2.0]
        );

        // Bow aiming via aiming_bow raises both arms horizontally toward pitch.
        let bow = PlayerAnimState {
            aiming_bow: true,
            head_pitch_deg: -15.0,
            head_yaw_deg: 10.0,
            ..Default::default()
        };
        let mut m_bow = ModelPlayer::new(false);
        m_bow.set_rotation_angles(&bow);
        assert!((m_bow.right_arm.rotate_x - (-FRAC_PI_2 + (-15.0_f32).to_radians())).abs() < 0.1);
        assert!((m_bow.left_arm.rotate_x - (-FRAC_PI_2 + (-15.0_f32).to_radians())).abs() < 0.1);
        assert_eq!(m_bow.right_armwear.rotate_x, m_bow.right_arm.rotate_x);

        // Death time tips body sideways up to 90 degrees, flattening vertical extent into horizontal X.
        assert_eq!(death_tip_angle_deg(0.0), 0.0);
        assert!((death_tip_angle_deg(20.0) - 90.0).abs() < 1e-5);

        let mut v_alive = Vec::new();
        let mut i_alive = Vec::new();
        build_player_mesh([0.0, 64.0, 0.0], &PlayerAnimState::default(), &mut v_alive, &mut i_alive);

        let dead = PlayerAnimState {
            death_time: 20.0,
            ..Default::default()
        };
        let mut v_dead = Vec::new();
        let mut i_dead = Vec::new();
        build_player_mesh([0.0, 64.0, 0.0], &dead, &mut v_dead, &mut i_dead);
        assert_valid_cuboids("DeadPlayer", &v_dead, &i_dead);

        let alive_h = v_alive.iter().map(|v| v.pos[1]).fold(f32::NEG_INFINITY, f32::max)
            - v_alive.iter().map(|v| v.pos[1]).fold(f32::INFINITY, f32::min);
        let dead_h = v_dead.iter().map(|v| v.pos[1]).fold(f32::NEG_INFINITY, f32::max)
            - v_dead.iter().map(|v| v.pos[1]).fold(f32::INFINITY, f32::min);
        let dead_w = v_dead.iter().map(|v| v.pos[0]).fold(f32::NEG_INFINITY, f32::max)
            - v_dead.iter().map(|v| v.pos[0]).fold(f32::INFINITY, f32::min);
        assert!(dead_h < alive_h * 0.6, "dead height {dead_h} should shrink vs alive {alive_h}");
        assert!(dead_w > 1.7, "dead player tipped 90° should span ~1.9 blocks horizontally: {dead_w}");
    }

    #[test]
    fn build_cape_mesh_emits_valid_10x16x1_cuboid_with_tilt_and_sneak() {
        let mut v_idle = Vec::new();
        let mut i_idle = Vec::new();
        build_cape_mesh(
            [1.0, 64.0, -2.0],
            &PlayerAnimState::default(),
            0.0,
            0.0,
            &mut v_idle,
            &mut i_idle,
        );
        assert_eq!(v_idle.len(), PLAYER_CAPE_VERTEX_COUNT);
        assert_eq!(i_idle.len(), PLAYER_CAPE_INDEX_COUNT);
        assert_valid_cuboids("CapeIdle", &v_idle, &i_idle);

        let mut v_sprint = Vec::new();
        let mut i_sprint = Vec::new();
        build_cape_mesh(
            [1.0, 64.0, -2.0],
            &PlayerAnimState {
                is_sneaking: true,
                ..Default::default()
            },
            45.0,
            12.0,
            &mut v_sprint,
            &mut i_sprint,
        );
        assert_valid_cuboids("CapeSprintSneak", &v_sprint, &i_sprint);

        let delta: f32 = v_idle
            .iter()
            .zip(&v_sprint)
            .map(|(a, b)| (Vec3::from(a.pos) - Vec3::from(b.pos)).length())
            .sum();
        assert!(delta > 1.0, "cape tilt + sneak should visibly lift cape: delta={delta}");
    }

    #[test]
    fn spectator_head_only_and_sleeping_bed_pose_match_render_player() {
        // 1. Spectator `head_only` (`RenderPlayer.java:57-60`): emits ONLY head + headwear (2 cuboids = 48 verts)
        // even when hat bit is hidden in `hidden_skin_parts`.
        let mut hv = Vec::new();
        let mut hi = Vec::new();
        let spec_anim = PlayerAnimState {
            head_only: true,
            hidden_skin_parts: 0x7F,
            ..Default::default()
        };
        build_player_mesh([0.0, 64.0, 0.0], &spec_anim, &mut hv, &mut hi);
        assert_eq!(hv.len(), 2 * BOX_VERTEX_COUNT);
        assert_eq!(hi.len(), 2 * BOX_INDEX_COUNT);
        assert_valid_cuboids("SpectatorHeadOnly", &hv, &hi);

        // 2. Sleeping `sleeping_bed_yaw_deg` (`RenderPlayer.java:148-151`): lays body horizontally!
        let mut sv = Vec::new();
        let mut si = Vec::new();
        let sleep_anim = PlayerAnimState {
            sleeping_bed_yaw_deg: Some(90.0), // SOUTH bed
            ..Default::default()
        };
        build_player_mesh([0.0, 64.0, 0.0], &sleep_anim, &mut sv, &mut si);
        assert_valid_cuboids("SleepingPlayer", &sv, &si);
        let sleep_h = sv.iter().map(|v| v.pos[1]).fold(f32::NEG_INFINITY, f32::max)
            - sv.iter().map(|v| v.pos[1]).fold(f32::INFINITY, f32::min);
        let sleep_z = sv.iter().map(|v| v.pos[2]).fold(f32::NEG_INFINITY, f32::max)
            - sv.iter().map(|v| v.pos[2]).fold(f32::INFINITY, f32::min);
        assert!(sleep_h < 0.8, "Sleeping player should be flat vertically, got {sleep_h}");
        assert!(sleep_z > 1.6, "SOUTH-bed sleeping player should span >1.6 blocks along Z, got {sleep_z}");
    }
}
