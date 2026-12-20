//! Exact Minecraft 1.8.9 `ModelBiped` / `ModelPlayer` geometry and animations.
//!
//! Dimensions, UV coordinates, and `set_rotation_angles` follow
//! `net.minecraft.client.model.ModelBiped`, `net.minecraft.client.model.ModelPlayer`,
//! `net.minecraft.client.renderer.entity.RendererLivingEntity`, and
//! `net.minecraft.client.renderer.entity.RenderPlayer` from Minecraft 1.8.9.

use core::f32::consts::{FRAC_PI_2, FRAC_PI_6, PI};
use glam::Mat4;

use crate::box_mesh::{
    BOX_INDEX_COUNT, BOX_VERTEX_COUNT, EntityVertex, MODEL_SCALE, ModelBoxPart,
};

/// `PI / 10.0` (`0.31415927`), used by `ModelBiped` for held item, sword-blocking, and riding leg spread.
const FRAC_PI_10: f32 = 0.314_159_27;
/// `PI / 5.0` (`0.62831855`), used by `ModelBiped` for seated riding arm & leg pitch.
const FRAC_PI_5: f32 = PI / 5.0;

/// Vanilla 1.8.9 `EntityPlayer.getYOffset()` vertical sitting offset (`-0.35` blocks), applied by
/// `Entity.updateRiderPosition` so a seated player sits inside a minecart/boat or flush on a horse saddle.
pub const PLAYER_RIDING_Y_OFFSET: f32 = -0.35;

/// Vanilla 1.8.9 `RendererLivingEntity.doRender` vertical model offset (`-1.5078125F`,
/// `RendererLivingEntity.java:111`), placing feet (`y_model = 24`) `1/128` block above ground
/// to prevent Z-fighting with the floor.
pub const LIVING_ENTITY_Y_OFFSET: f32 = -1.5078125;

/// Player render scale factor from `RenderPlayer.preRenderCallback` (`15.0 / 16.0 = 0.9375`).
///
/// A 32-pixel-tall biped (`2.0` blocks at `1/16`) scaled by `0.9375` places the top of the
/// head cleanly at `y + 1.875` blocks (with feet at `y`).
pub const PLAYER_RENDER_SCALE: f32 = 0.9375;

/// Number of cuboid parts in the 7-part player biped model.
pub const PLAYER_PART_COUNT: usize = 7;

/// Total vertices appended per `build_player_mesh` call (`7 * 24 = 168`).
pub const PLAYER_VERTEX_COUNT: usize = PLAYER_PART_COUNT * BOX_VERTEX_COUNT;

/// Total triangle indices appended per `build_player_mesh` call (`7 * 36 = 252`).
pub const PLAYER_INDEX_COUNT: usize = PLAYER_PART_COUNT * BOX_INDEX_COUNT;

/// Neutral white vertex tint when not taking damage.
pub const DEFAULT_COLOR: [f32; 4] = [1.0, 1.0, 1.0, 1.0];

/// Red damage flash tint applied when `PlayerAnimState::hurt_flash` is `true`.
pub const HURT_FLASH_COLOR: [f32; 4] = [1.0, 0.45, 0.45, 1.0];

/// Input animation state for rendering a Minecraft 1.8.9 player / biped entity.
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
    /// Whether the player is drawing/aiming a bow.
    pub aimed_bow: bool,
    /// Applies the red hurt flash tint (`[1.0, 0.45, 0.45, 1.0]`) when `true`.
    pub hurt_flash: bool,
}

/// 7-part Minecraft 1.8.9 player biped model (classic 4px arms, 64x64 skin layout).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ModelBiped {
    pub head: ModelBoxPart,
    pub headwear: ModelBoxPart,
    pub body: ModelBoxPart,
    pub right_arm: ModelBoxPart,
    pub left_arm: ModelBoxPart,
    pub right_leg: ModelBoxPart,
    pub left_leg: ModelBoxPart,
}

impl Default for ModelBiped {
    fn default() -> Self {
        Self::new_player()
    }
}

impl ModelBiped {
    /// Constructs a Minecraft 1.8.9 `ModelPlayer` (classic 4px arms) on a 64x64 skin sheet.
    #[must_use]
    pub const fn new_player() -> Self {
        Self {
            // ModelBiped.java lines 31-53 + ModelPlayer.java lines 38-51 (64x64 UV layout).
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
            right_arm: ModelBoxPart::new(
                40,
                16,
                [-3.0, -2.0, -2.0],
                [4, 12, 4],
                0.0,
                [-5.0, 2.0, 0.0],
            ),
            left_arm: ModelBoxPart::new(
                32,
                48,
                [-1.0, -2.0, -2.0],
                [4, 12, 4],
                0.0,
                [5.0, 2.0, 0.0],
            ),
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
        }
    }

    /// Constructs the classic 4px `ModelPlayer.bipedRightArmwear` outer sleeve cuboid
    /// (`ModelPlayer.java:44-46`: `(40, 32)` UV, `[-3, -2, -2]`, `4×12×4`, `+0.25` inflation,
    /// pivot `[-5, 2, 0]` matching `copyModelAngles(bipedRightArm, bipedRightArmwear)`).
    #[must_use]
    pub const fn new_right_armwear() -> ModelBoxPart {
        ModelBoxPart::new(
            40,
            32,
            [-3.0, -2.0, -2.0],
            [4, 12, 4],
            0.25,
            [-5.0, 2.0, 0.0],
        )
    }

    /// Returns the posed `ModelPlayer.bipedRightArmwear` second-layer sleeve cuboid matching
    /// `self.right_arm`'s current pivot and rotation angles (`ModelPlayer.java:108`).
    #[must_use]
    pub fn right_armwear(&self) -> ModelBoxPart {
        let mut wear = Self::new_right_armwear();
        wear.copy_angles_from(&self.right_arm);
        wear
    }

    /// Returns all 7 parts in `ModelBiped.render` draw order.
    #[must_use]
    pub fn parts(&self) -> [&ModelBoxPart; PLAYER_PART_COUNT] {
        [
            &self.head,
            &self.body,
            &self.right_arm,
            &self.left_arm,
            &self.right_leg,
            &self.left_leg,
            &self.headwear,
        ]
    }

    /// Applies exact Minecraft 1.8.9 `ModelBiped.setRotationAngles` math from `anim`.
    pub fn set_rotation_angles(&mut self, anim: &PlayerAnimState) {
        self.set_rotation_angles_with_riding(anim, false);
    }

    /// Applies exact Minecraft 1.8.9 `ModelBiped.setRotationAngles` math from `anim` with
    /// explicit `is_riding` seated pose (`ModelBiped.java:104-111`: arms pitched forward `-PI/5`,
    /// legs pitched forward `-2*PI/5` (`-72°`) and splayed outward `±PI/10`) in exact vanilla order
    /// before held-item, attack-swing, sneaking, and bow-aiming overrides.
    pub fn set_rotation_angles_with_riding(&mut self, anim: &PlayerAnimState, is_riding: bool) {
        let net_head_yaw_deg = wrap_degrees(anim.head_yaw_deg - anim.body_yaw_deg);
        self.head.rotate_y = net_head_yaw_deg.to_radians();
        self.head.rotate_x = anim.head_pitch_deg.to_radians();
        self.head.rotate_z = 0.0;

        // Walking arm & leg swing (ModelBiped.java lines 96-103).
        let swing_amp = anim.limb_swing_amount;
        let (arm_swing, leg_swing) = if swing_amp != 0.0 {
            let cos_phase = crate::box_mesh::fast_cos_f32(anim.limb_swing * 0.6662);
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

        // Seated riding pose (ModelBiped.java lines 104-111).
        if is_riding {
            self.right_arm.rotate_x += -FRAC_PI_5;
            self.left_arm.rotate_x += -FRAC_PI_5;
            self.right_leg.rotate_x = -FRAC_PI_5 * 2.0;
            self.left_leg.rotate_x = -FRAC_PI_5 * 2.0;
            self.right_leg.rotate_y = FRAC_PI_10;
            self.left_leg.rotate_y = -FRAC_PI_10;
        }

        // Held item / sword block-hit right-arm pose (ModelBiped.java lines 117-132).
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

        // Attack swing arc (ModelBiped.java lines 133-152).
        self.body.rotate_y = 0.0;
        self.body.rotate_z = 0.0;
        self.right_arm.pivot = [-5.0, 2.0, 0.0];
        self.left_arm.pivot = [5.0, 2.0, 0.0];
        if anim.swing_progress > 0.0 {
            let swing = anim.swing_progress.clamp(0.0, 1.0);
            self.body.rotate_y = crate::box_mesh::fast_sin_f32(swing.sqrt() * PI * 2.0) * 0.2;
            let (sin_body, cos_body) = crate::box_mesh::fast_sin_cos_f32(self.body.rotate_y);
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
            let f1 = crate::box_mesh::fast_sin_f32(f * PI);
            let sin_swing_pi = crate::box_mesh::fast_sin_f32(swing * PI);
            let f2 = sin_swing_pi * -(self.head.rotate_x - 0.7) * 0.75;
            self.right_arm.rotate_x -= f1 * 1.2 + f2;
            self.right_arm.rotate_y += self.body.rotate_y * 2.0;
            self.right_arm.rotate_z += sin_swing_pi * -0.4;
        }

        // Sneaking body tilt and hip/head offset (ModelBiped.java lines 154-170).
        if anim.is_sneaking && !is_riding {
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

        // Idle arm breathing sway (ModelBiped.java lines 172-175).
        let sway_z = crate::box_mesh::fast_cos_f32(anim.age_in_ticks * 0.09) * 0.05 + 0.05;
        let sway_x = crate::box_mesh::fast_sin_f32(anim.age_in_ticks * 0.067) * 0.05;
        self.right_arm.rotate_z += sway_z;
        self.left_arm.rotate_z -= sway_z;
        self.right_arm.rotate_x += sway_x;
        self.left_arm.rotate_x -= sway_x;

        // Bow aiming pose (ModelBiped.java lines 176-191).
        if anim.aimed_bow {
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

        // Headwear follows head exactly (ModelBiped.java line 193).
        self.headwear.copy_angles_from(&self.head);
    }

    /// Computes the world-space transform converting Minecraft Y-down model coordinates into
    /// Y-up world coordinates at `world_pos` (with feet resting cleanly at `world_pos[1]`).
    #[must_use]
    pub fn world_transform(world_pos: [f32; 3], anim: &PlayerAnimState) -> Mat4 {
        // Matches RendererLivingEntity.doRender + RenderPlayer.preRenderCallback + ModelBiped.render:
        // 1. Translate to entity world position (x, y, z)
        // 2. Rotate Y by (180° - body_yaw_deg) so model -Z faces world yaw direction
        // 3. Scale (-1, -1, 1) to flip Y-down model space to Y-up world space (proper det = +1)
        // 4. Scale 0.9375 (15/16) player model scale
        // 5. Translate (0, -24/16, 0) = (0, -1.5, 0) so feet (y = +24 px) sit at world y = 0
        // 6. If sneaking, apply ModelBiped.render's translate(0, 0.2, 0)
        let (s, c) = crate::box_mesh::fast_sin_cos_f32((180.0 - anim.body_yaw_deg).to_radians());
        let sc = PLAYER_RENDER_SCALE;
        let y_off = LIVING_ENTITY_Y_OFFSET + if anim.is_sneaking { 0.2 } else { 0.0 };
        Mat4::from_cols(
            glam::Vec4::new(-sc * c, 0.0, sc * s, 0.0),
            glam::Vec4::new(0.0, -sc, 0.0, 0.0),
            glam::Vec4::new(sc * s, 0.0, sc * c, 0.0),
            glam::Vec4::new(world_pos[0], world_pos[1] - sc * y_off, world_pos[2], 1.0),
        )
    }

    /// Appends all 7 posed biped parts to `vertices` and `indices`.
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

        vertices.reserve(PLAYER_VERTEX_COUNT);
        indices.reserve(PLAYER_INDEX_COUNT);

        for part in self.parts() {
            part.append_mesh(base_transform, MODEL_SCALE, color, vertices, indices);
        }
    }
}

/// Builds and appends a complete indexed 3D Minecraft 1.8.9 player mesh at `world_pos`.
///
/// Appends 168 vertices (7 parts * 24 vertices) and 252 triangle indices (7 parts * 36 indices)
/// using CCW front-face winding in Y-up world space. When `anim.hurt_flash` is `true`, vertices
/// receive the red damage tint `[1.0, 0.45, 0.45, 1.0]`.
pub fn build_player_mesh(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    build_player_mesh_with_riding(world_pos, anim, false, vertices, indices);
}

/// Builds and appends a 7-part Minecraft 1.8.9 `ModelBiped` player mesh at `world_pos` with
/// explicit seated riding pose (`is_riding`, `ModelBiped.java:104-111`).
pub fn build_player_mesh_with_riding(
    world_pos: [f32; 3],
    anim: &PlayerAnimState,
    is_riding: bool,
    vertices: &mut Vec<EntityVertex>,
    indices: &mut Vec<u32>,
) {
    let mut model = ModelBiped::new_player();
    model.set_rotation_angles_with_riding(anim, is_riding);
    let mut effective_anim = *anim;
    if is_riding {
        effective_anim.is_sneaking = false;
    }
    model.append_mesh(world_pos, &effective_anim, vertices, indices);
}

/// Wraps an angle in degrees into `[-180.0, 180.0)` matching `MathHelper.wrapAngleTo180_float`.
#[inline]
pub(crate) fn wrap_degrees(mut deg: f32) -> f32 {
    deg %= 360.0;
    if deg >= 180.0 {
        deg -= 360.0;
    }
    if deg < -180.0 {
        deg += 360.0;
    }
    deg
}
