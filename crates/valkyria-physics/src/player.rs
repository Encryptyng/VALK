//! Exact Minecraft 1.8.9 player physics simulation and movement packet synchronization.
//!
//! Derived line-by-line from decompiled vanilla 1.8.9:
//! - `net.minecraft.entity.Entity` (`moveEntity`, `moveFlying`, `resetPositionToBB`, `handleWaterMovement`, `isInLava`)
//! - `net.minecraft.entity.EntityLivingBase` (`onLivingUpdate`, `moveEntityWithHeading`, `jump`, `isOnLadder`)
//! - `net.minecraft.entity.player.EntityPlayer` (`onLivingUpdate`, `moveEntityWithHeading`, `attackTargetEntityWithCurrentItem`)
//! - `net.minecraft.client.entity.EntityPlayerSP` (`onLivingUpdate`, `onUpdateWalkingPlayer`)
//! - `net.minecraft.util.MovementInputFromOptions` (`updatePlayerMoveState`)

mod contacts;
mod packets;

pub use contacts::{ExtraAabbWorld, boat_solid_aabb_189};
use valkyria_core::jmath;
pub use packets::{EntityAction, MovementPacketOut, WalkingPacket};

use crate::aabb::Aabb;
use crate::entity_physics::{FallLandingSurface, compute_fall_damage};
use crate::world_view::{PhysicsWorld, SLIME_SLIPPERINESS};

/// Standard standing player bounding-box width in 1.8.9 (`0.6F`).
pub const PLAYER_WIDTH: f32 = 0.6;
/// Standard standing player bounding-box height in 1.8.9 (`1.8F`).
pub const PLAYER_HEIGHT: f32 = 1.8;
/// Standard player step-up height in 1.8.9 (`0.6F`).
pub const PLAYER_STEP_HEIGHT: f32 = 0.6;
/// Base player walk speed attribute in 1.8.9 (`0.10000000149011612`, i.e. `0.1F as f64`).
pub const BASE_WALK_SPEED: f64 = 0.10000000149011612;
/// Base player air acceleration (`EntityPlayer.speedInAir = 0.02F`).
pub const BASE_SPEED_IN_AIR: f32 = 0.02;
/// Base creative/spectator fly speed (`PlayerCapabilities.flySpeed = 0.05F`).
pub const BASE_FLY_SPEED: f32 = 0.05;
/// Sprinting attribute modifier (`EntityLivingBase.sprintingSpeedBoostModifier`, op 2).
const SPRINT_SPEED_MODIFIER: f64 = 0.30000001192092896;
/// Speed potion attribute modifier per level (`Potion.moveSpeed`, op 2).
const SPEED_POTION_MODIFIER: f64 = 0.20000000298023224;
/// Slowness potion attribute modifier per level (`Potion.moveSlowdown`, op 2).
const SLOWNESS_POTION_MODIFIER: f64 = -0.15000000596046448;
/// Velocity deadzone clamp in 1.8.9 `EntityLivingBase.onLivingUpdate`.
const VELOCITY_DEADZONE: f64 = 0.005;
/// Vanilla 1.8.9 `EntityPlayer.onUpdate()` horizontal world-coordinate clamp (`2.9999999E7`).
const WORLD_POS_CLAMP: f64 = 2.9999999e7;
/// Vanilla 1.8.9 `BlockSoulSand` collision height (`1.0 - 0.125F = 0.875`).
const SOUL_SAND_HEIGHT: f64 = 0.875;

/// Per-tick player movement controls (mirrors `MovementInputFromOptions` + sprint/use-item state).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PlayerInput {
    pub forward: bool,
    pub backward: bool,
    pub left: bool,
    pub right: bool,
    pub jump: bool,
    pub sneak: bool,
    pub sprint: bool,
    pub using_item: bool,
}

/// Complete 1.8.9 local player physics and packet-synchronization state.
#[derive(Debug, Clone)]
pub struct PlayerPhysicsState {
    // World position & bounding box
    pub pos_x: f64,
    pub pos_y: f64,
    pub pos_z: f64,
    pub prev_pos_x: f64,
    pub prev_pos_y: f64,
    pub prev_pos_z: f64,
    pub bb: Aabb,

    // Velocity
    pub motion_x: f64,
    pub motion_y: f64,
    pub motion_z: f64,

    // Orientation (degrees)
    pub yaw: f32,
    pub pitch: f32,
    pub prev_yaw: f32,
    pub prev_pitch: f32,

    // Dimensions & step height
    pub width: f32,
    pub height: f32,
    pub step_height: f32,

    // Collision & environment flags
    pub on_ground: bool,
    pub is_collided_horizontally: bool,
    pub is_collided_vertically: bool,
    pub is_collided: bool,
    pub is_air_borne: bool,
    pub in_water: bool,
    pub is_in_web: bool,
    pub no_clip: bool,
    pub fall_distance: f32,
    /// Raw fall damage computed on the most recent ground impact (`Block.onFallenUpon` ->
    /// `EntityPlayer.fall` -> `EntityLivingBase.fall`). `0.0` while airborne, in water/web,
    /// when `allow_flying`, or when landing on a Slime Block without sneaking.
    pub last_fall_damage: f32,

    // Movement state
    pub sprinting: bool,
    pub sneaking: bool,
    /// Whether the player is currently sleeping in a bed (`EntityPlayer.sleeping`).
    pub sleeping: bool,
    /// Whether the player is currently mounted on an entity (`Entity.isRiding()`).
    pub is_riding: bool,
    pub is_jumping: bool,
    pub move_strafing: f32,
    pub move_forward: f32,
    pub jump_movement_factor: f32,
    pub speed_in_air: f32,
    pub walk_speed: f64,
    /// Server-sent `S20PacketEntityProperties` `generic.movementSpeed` modifiers keyed by UUID
    /// `(amount, operation)` (`0` = add, `1` = add multiplied base, `2` = multiply total),
    /// including vanilla Sprint/Speed/Slowness UUIDs when synced by the server.
    pub movement_speed_modifiers: std::collections::BTreeMap<[u8; 16], (f64, i8)>,
    pub fly_speed: f32,
    pub is_flying: bool,
    pub allow_flying: bool,
    pub is_spectator: bool,

    // Timers & status modifiers
    pub jump_ticks: u32,
    pub sprint_toggle_timer: u32,
    pub sprinting_ticks_left: u32,
    pub food_level: i32,
    pub has_blindness: bool,
    /// Signed Speed potion level (`0` = none, `1` = Speed I, `2` = Speed II, `-5` = amp `-6`).
    pub speed_potion_level: i32,
    /// Signed Slowness potion level (`0` = none, `1` = Slowness I, `-1` = amp `-2`).
    pub slowness_potion_level: i32,
    /// Signed Jump Boost potion level (`0` = none, `1` = Jump Boost I, `-5` = amp `-6`).
    pub jump_boost_level: i32,
    /// Depth Strider enchantment level (`0..=3`).
    pub depth_strider_level: u8,

    // Previous tick input values (for EntityPlayerSP double-tap sprint logic)
    prev_input_sneak: bool,
    prev_input_forward: f32,

    // Packet synchronization state (EntityPlayerSP.onUpdateWalkingPlayer)
    pub last_reported_pos_x: f64,
    pub last_reported_pos_y: f64,
    pub last_reported_pos_z: f64,
    pub last_reported_yaw: f32,
    pub last_reported_pitch: f32,
    pub server_sprint_state: bool,
    pub server_sneak_state: bool,
    pub position_update_ticks: u32,
}

impl PlayerPhysicsState {
    /// Creates a new standing player at `(x, y, z)` looking at `(yaw, pitch)`.
    pub fn new(x: f64, y: f64, z: f64, yaw: f32, pitch: f32) -> Self {
        let bb = Aabb::for_entity(x, y, z, PLAYER_WIDTH, PLAYER_HEIGHT);
        Self {
            pos_x: x,
            pos_y: y,
            pos_z: z,
            prev_pos_x: x,
            prev_pos_y: y,
            prev_pos_z: z,
            bb,
            motion_x: 0.0,
            motion_y: 0.0,
            motion_z: 0.0,
            yaw,
            pitch,
            prev_yaw: yaw,
            prev_pitch: pitch,
            width: PLAYER_WIDTH,
            height: PLAYER_HEIGHT,
            step_height: PLAYER_STEP_HEIGHT,
            on_ground: false,
            is_collided_horizontally: false,
            is_collided_vertically: false,
            is_collided: false,
            is_air_borne: false,
            in_water: false,
            is_in_web: false,
            no_clip: false,
            fall_distance: 0.0,
            last_fall_damage: 0.0,
            sprinting: false,
            sneaking: false,
            sleeping: false,
            is_riding: false,
            is_jumping: false,
            move_strafing: 0.0,
            move_forward: 0.0,
            jump_movement_factor: BASE_SPEED_IN_AIR,
            speed_in_air: BASE_SPEED_IN_AIR,
            walk_speed: BASE_WALK_SPEED,
            movement_speed_modifiers: std::collections::BTreeMap::new(),
            fly_speed: BASE_FLY_SPEED,
            is_flying: false,
            allow_flying: false,
            is_spectator: false,
            jump_ticks: 0,
            sprint_toggle_timer: 0,
            sprinting_ticks_left: 0,
            food_level: 20,
            has_blindness: false,
            speed_potion_level: 0,
            slowness_potion_level: 0,
            jump_boost_level: 0,
            depth_strider_level: 0,
            prev_input_sneak: false,
            prev_input_forward: 0.0,
            last_reported_pos_x: 0.0,
            last_reported_pos_y: 0.0,
            last_reported_pos_z: 0.0,
            last_reported_yaw: 0.0,
            last_reported_pitch: 0.0,
            server_sprint_state: false,
            server_sneak_state: false,
            position_update_ticks: 0,
        }
    }

    /// Sets player position and rebuilds the entity AABB (`Entity.setPosition`).
    pub fn set_position(&mut self, x: f64, y: f64, z: f64) {
        self.pos_x = x;
        self.pos_y = y;
        self.pos_z = z;
        self.bb = Aabb::for_entity(x, y, z, self.width, self.height);
    }

    /// Sets entity collision dimensions (`Entity.setSize(float width, float height)`, `Entity.java:203-216`):
    /// e.g. `(0.2, 0.2)` while sleeping (`EntityPlayer.trySleep`) and `(0.6, 1.8)` on wake (`wakeUpPlayer`).
    pub fn set_size(&mut self, width: f32, height: f32) {
        if (width - self.width).abs() > f32::EPSILON || (height - self.height).abs() > f32::EPSILON {
            self.width = width;
            self.height = height;
            let w = f64::from(width);
            let h = f64::from(height);
            self.bb = Aabb::new(
                self.bb.min_x,
                self.bb.min_y,
                self.bb.min_z,
                self.bb.min_x + w,
                self.bb.min_y + h,
                self.bb.min_z + w,
            );
        }
    }

    /// Sets rotation angles, clamping pitch to `[-90.0, 90.0]`.
    pub fn set_rotation(&mut self, yaw: f32, pitch: f32) {
        self.yaw = yaw;
        self.pitch = pitch.clamp(-90.0, 90.0);
    }

    /// Recomputes `(pos_x, pos_y, pos_z)` from the current AABB (`Entity.resetPositionToBB`).
    #[inline]
    pub fn reset_position_to_bb(&mut self) {
        self.pos_x = (self.bb.min_x + self.bb.max_x) / 2.0;
        self.pos_y = self.bb.min_y;
        self.pos_z = (self.bb.min_z + self.bb.max_z) / 2.0;
    }

    /// Exact `EntityPlayerSP.isSneaking()` (lines 471-474):
    /// `movementInput.sneak && !this.sleeping`.
    #[inline]
    pub const fn is_sneaking(&self) -> bool {
        self.sneaking && !self.sleeping
    }

    /// Vanilla 1.8.9 eye height (`EntityPlayer.java:1644-1655`):
    /// `1.62F` standing, `0.2F` sleeping, `-0.08F` when sneaking (`1.54F`).
    #[inline]
    pub fn eye_height(&self) -> f32 {
        let mut h = 1.62_f32;
        if self.sleeping {
            h = 0.2_f32;
        }
        if self.is_sneaking() {
            h -= 0.08_f32;
        }
        h
    }

    /// Vanilla 1.8.9 `EntityLivingBase.sprintingSpeedBoostModifierUUID`.
    pub const SPRINT_SPEED_UUID: [u8; 16] = [
        0x66, 0x2A, 0x6B, 0x8D, 0xDA, 0x3E, 0x4C, 0x1C, 0x88, 0x13, 0x96, 0xEA, 0x60, 0x97, 0x27, 0x8D,
    ];

    /// Vanilla 1.8.9 `Potion.moveSpeed` attribute modifier UUID (`91AEAA56-376B-4498-935B-2F7F68070635`).
    pub const SPEED_POTION_UUID: [u8; 16] = [
        0x91, 0xAE, 0xAA, 0x56, 0x37, 0x6B, 0x44, 0x98, 0x93, 0x5B, 0x2F, 0x7F, 0x68, 0x07, 0x06, 0x35,
    ];

    /// Vanilla 1.8.9 `Potion.moveSlowdown` attribute modifier UUID (`7107DE5E-7CE8-4030-940E-514C1F160890`).
    pub const SLOWNESS_POTION_UUID: [u8; 16] = [
        0x71, 0x07, 0xDE, 0x5E, 0x7C, 0xE8, 0x40, 0x30, 0x94, 0x0E, 0x51, 0x4C, 0x1F, 0x16, 0x08, 0x90,
    ];

    /// Sets sprinting state identically to `EntityPlayerSP.setSprinting` / `EntityLivingBase.setSprinting`,
    /// adding or removing `SPRINT_SPEED_UUID` in `movement_speed_modifiers`.
    #[inline]
    pub fn set_sprinting(&mut self, sprinting: bool) {
        self.sprinting = sprinting;
        self.sprinting_ticks_left = if sprinting { 600 } else { 0 };
        self.movement_speed_modifiers.remove(&Self::SPRINT_SPEED_UUID);
        if sprinting {
            self.movement_speed_modifiers
                .insert(Self::SPRINT_SPEED_UUID, (SPRINT_SPEED_MODIFIER, 2));
        }
    }

    /// Replaces `generic.movementSpeed` base value and ALL server attribute modifiers from
    /// `S20PacketEntityProperties` (`NetHandlerPlayClient.handleEntityProperties`), keeping
    /// Speed, Slowness, and Sprint UUIDs intact for 1-to-1 GrimAC/vanilla parity.
    pub fn set_movement_speed_attribute(&mut self, base_value: f64, modifiers: &[([u8; 16], f64, i8)]) {
        if base_value.is_finite() {
            self.walk_speed = base_value.clamp(0.0, 1024.0);
        }
        self.movement_speed_modifiers.clear();
        for &(uuid, amount, op) in modifiers {
            if amount.is_finite() && matches!(op, 0 | 1 | 2) {
                self.movement_speed_modifiers.insert(uuid, (amount, op));
            }
        }
    }

    /// Effective `getAIMoveSpeed()` attribute value (`SharedMonsterAttributes.movementSpeed`).
    ///
    /// Exact vanilla 1.8.9 `ModifiableAttributeInstance.computeValue()` (`ModifiableAttributeInstance.java:138-156`):
    /// op 0 additive -> op 1 additive-base multiplier -> op 2 multiplicative modifiers -> final `[0.0, 1024.0]` clamp.
    /// Avoids double-multiplying Speed/Slowness when `S20` server modifiers already contain their vanilla UUIDs.
    pub fn ai_move_speed(&self) -> f32 {
        let mut d0 = self.walk_speed;
        for &(amount, op) in self.movement_speed_modifiers.values() {
            if op == 0 {
                d0 += amount;
            }
        }
        let mut d1 = d0;
        for &(amount, op) in self.movement_speed_modifiers.values() {
            if op == 1 {
                d1 += d0 * amount;
            }
        }
        for &(amount, op) in self.movement_speed_modifiers.values() {
            if op == 2 {
                d1 *= 1.0 + amount;
            }
        }
        if self.speed_potion_level != 0 && !self.movement_speed_modifiers.contains_key(&Self::SPEED_POTION_UUID) {
            d1 *= 1.0 + SPEED_POTION_MODIFIER * (self.speed_potion_level as f64);
        }
        if self.slowness_potion_level != 0 && !self.movement_speed_modifiers.contains_key(&Self::SLOWNESS_POTION_UUID) {
            d1 *= 1.0 + SLOWNESS_POTION_MODIFIER * (self.slowness_potion_level as f64);
        }
        d1.clamp(0.0, 1024.0) as f32
    }

    /// Marks the player as inside a cobweb (`EntityPlayer.setInWeb` -> `Entity.setInWeb`),
    /// setting `is_in_web = true` and resetting `fall_distance = 0.0` unless flying.
    #[inline]
    pub fn set_in_web(&mut self) {
        if !self.is_flying {
            self.is_in_web = true;
            self.fall_distance = 0.0;
        }
    }

    /// Applies 1.8.9 melee hit sprint-reset (`EntityPlayer.attackTargetEntityWithCurrentItem`,
    /// lines 987-989): `motionX *= 0.6; motionZ *= 0.6; setSprinting(false)`.
    pub fn apply_attack_sprint_reset(&mut self) {
        self.motion_x *= 0.6;
        self.motion_z *= 0.6;
        self.set_sprinting(false);
    }

    /// Checks whether the player is currently in lava (`Entity.isInLava`).
    #[inline]
    pub fn is_in_lava(&self, world: &dyn PhysicsWorld) -> bool {
        crate::movement::in_lava(self.bb, world)
    }

    /// Checks whether the player's feet are in a climbable block (`EntityLivingBase.isOnLadder`).
    #[inline]
    pub fn is_on_ladder(&self, world: &dyn PhysicsWorld) -> bool {
        if self.is_spectator {
            return false;
        }
        let x = jmath::floor_double(self.pos_x);
        let y = jmath::floor_double(self.bb.min_y);
        let z = jmath::floor_double(self.pos_z);
        world.is_on_ladder(x, y, z)
    }

    /// Updates `in_water`, applies vanilla `0.014 * normalized_flow` water current push
    /// when `!self.is_flying` (`World.handleMaterialAcceleration`), and clears `fall_distance`
    /// when touching water (`Entity.handleWaterMovement`).
    fn handle_water_movement(&mut self, world: &dyn PhysicsWorld) {
        self.in_water = crate::movement::apply_water_current(
            self.bb,
            world,
            !self.is_flying,
            &mut self.motion_x,
            &mut self.motion_y,
            &mut self.motion_z,
        );
        if self.in_water {
            self.fall_distance = 0.0;
        }
    }

    /// Exact `EntityPlayerSP.isOpenBlockSpace(BlockPos)` (lines 351-353):
    /// `!world.getBlockState(pos).getBlock().isNormalCube() && !world.getBlockState(pos.up()).getBlock().isNormalCube()`.
    fn is_open_block_space(x: i32, y: i32, z: i32, world: &dyn PhysicsWorld) -> bool {
        !Self::is_normal_cube(x, y, z, world) && !Self::is_normal_cube(x, y + 1, z, world)
    }

    fn is_normal_cube(x: i32, y: i32, z: i32, world: &dyn PhysicsWorld) -> bool {
        if let Some(normal) = world.is_normal_cube_at(x, y, z) {
            return normal;
        }
        let fx = x as f64;
        let fy = y as f64;
        let fz = z as f64;
        let probe = Aabb::from_raw(fx + 0.001, fy + 0.001, fz + 0.001, fx + 0.999, fy + 0.999, fz + 0.999);
        let mut boxes = Vec::new();
        world.collect_block_aabbs(probe, &mut boxes);
        boxes.iter().any(|b| {
            b.min_x <= fx
                && b.max_x >= fx + 1.0
                && b.min_y <= fy
                && b.max_y >= fy + 1.0
                && b.min_z <= fz
                && b.max_z >= fz + 1.0
        })
    }

    /// Exact `EntityPlayerSP.pushOutOfBlocks(double x, double y, double z)` (lines 299-349).
    ///
    /// When `!self.no_clip` and `(floor(x), floor(y), floor(z))` is not open block space,
    /// sets horizontal `motion_x` or `motion_z` to `±0.1F` toward the nearest adjacent
    /// open cardinal neighbor (`west`, `east`, `north`, `south`).
    pub fn push_out_of_blocks(&mut self, x: f64, y: f64, z: f64, world: &dyn PhysicsWorld) -> bool {
        if self.no_clip {
            return false;
        }
        let bx = jmath::floor_double(x);
        let by = jmath::floor_double(y);
        let bz = jmath::floor_double(z);
        let d0 = x - bx as f64;
        let d1 = z - bz as f64;
        if !Self::is_open_block_space(bx, by, bz, world) {
            let mut dir: i8 = -1;
            let mut best = 9999.0_f64;
            if Self::is_open_block_space(bx - 1, by, bz, world) && d0 < best {
                best = d0;
                dir = 0; // west (-X)
            }
            if Self::is_open_block_space(bx + 1, by, bz, world) && (1.0 - d0) < best {
                best = 1.0 - d0;
                dir = 1; // east (+X)
            }
            if Self::is_open_block_space(bx, by, bz - 1, world) && d1 < best {
                best = d1;
                dir = 4; // north (-Z)
            }
            if Self::is_open_block_space(bx, by, bz + 1, world) && (1.0 - d1) < best {
                dir = 5; // south (+Z)
            }
            let push = 0.1_f32 as f64;
            match dir {
                0 => self.motion_x = -push,
                1 => self.motion_x = push,
                4 => self.motion_z = -push,
                5 => self.motion_z = push,
                _ => {}
            }
        }
        false
    }

    /// Advances the player physics simulation by one 50 ms (20 TPS) Minecraft 1.8.9 tick.
    pub fn tick(&mut self, input: PlayerInput, world: &dyn PhysicsWorld) {
        // --- EntityPlayer.onUpdate() prelude ---
        self.no_clip = self.is_spectator;
        if self.is_spectator {
            self.on_ground = false;
        }

        // --- Entity.onEntityUpdate() ---
        self.prev_pos_x = self.pos_x;
        self.prev_pos_y = self.pos_y;
        self.prev_pos_z = self.pos_z;
        self.prev_yaw = self.yaw;
        self.prev_pitch = self.pitch;

        self.handle_water_movement(world);
        if self.is_in_lava(world) {
            self.fall_distance *= 0.5_f32;
        }

        // --- EntityPlayerSP.onLivingUpdate() ---
        if self.sprinting_ticks_left > 0 {
            self.sprinting_ticks_left -= 1;
            if self.sprinting_ticks_left == 0 {
                self.set_sprinting(false);
            }
        }

        if self.sprint_toggle_timer > 0 {
            self.sprint_toggle_timer -= 1;
        }

        let prev_sneak = self.prev_input_sneak;
        let sprint_threshold: f32 = 0.8;
        let prev_forward_high = self.prev_input_forward >= sprint_threshold;

        // MovementInputFromOptions.updatePlayerMoveState()
        let mut input_strafe: f32 = 0.0;
        let mut input_forward: f32 = 0.0;
        if input.forward {
            input_forward += 1.0;
        }
        if input.backward {
            input_forward -= 1.0;
        }
        if input.left {
            input_strafe += 1.0;
        }
        if input.right {
            input_strafe -= 1.0;
        }
        self.sneaking = input.sneak;
        if input.sneak {
            input_strafe = (input_strafe as f64 * 0.3) as f32;
            input_forward = (input_forward as f64 * 0.3) as f32;
        }

        // Item use slowdown (EntityPlayerSP lines 547-551)
        if input.using_item && !self.is_riding {
            input_strafe *= 0.2_f32;
            input_forward *= 0.2_f32;
            self.sprint_toggle_timer = 0;
        }

        // EntityPlayerSP lines 553-556: push out of solid blocks at all 4 horizontal corners
        if !self.no_clip {
            let push_y = self.bb.min_y + 0.5;
            let push_r = (self.width as f64) * 0.35;
            self.push_out_of_blocks(self.pos_x - push_r, push_y, self.pos_z + push_r, world);
            self.push_out_of_blocks(self.pos_x - push_r, push_y, self.pos_z - push_r, world);
            self.push_out_of_blocks(self.pos_x + push_r, push_y, self.pos_z - push_r, world);
            self.push_out_of_blocks(self.pos_x + push_r, push_y, self.pos_z + push_r, world);
        }

        self.prev_input_sneak = input.sneak;
        self.prev_input_forward = input_forward;

        // Sprint state transitions (EntityPlayerSP lines 557-584)
        let has_enough_food = (self.food_level as f32) > 6.0_f32 || self.allow_flying;
        if self.on_ground
            && !prev_sneak
            && !prev_forward_high
            && input_forward >= sprint_threshold
            && !self.sprinting
            && has_enough_food
            && !input.using_item
            && !self.has_blindness
        {
            if self.sprint_toggle_timer == 0 && !input.sprint {
                self.sprint_toggle_timer = 7;
            } else {
                self.set_sprinting(true);
            }
        }

        if !self.sprinting
            && input_forward >= sprint_threshold
            && has_enough_food
            && !input.using_item
            && !self.has_blindness
            && input.sprint
        {
            self.set_sprinting(true);
        }

        if self.sprinting && (input_forward < sprint_threshold || self.is_collided_horizontally || !has_enough_food) {
            self.set_sprinting(false);
        }

        // Flying vertical inputs (EntityPlayerSP lines 603-611)
        if self.is_flying {
            if input.sneak {
                self.motion_y -= (self.fly_speed * 3.0_f32) as f64;
            }
            if input.jump {
                self.motion_y += (self.fly_speed * 3.0_f32) as f64;
            }
        }

        // --- EntityPlayer.onLivingUpdate() -> EntityLivingBase.onLivingUpdate() ---
        self.living_update(input_strafe, input_forward, input.jump, world);

        // Update jumpMovementFactor AFTER super.onLivingUpdate() (EntityPlayer lines 463-466)
        self.jump_movement_factor = self.speed_in_air;
        if self.sprinting {
            self.jump_movement_factor = (self.jump_movement_factor as f64 + (self.speed_in_air as f64) * 0.3) as f32;
        }

        // EntityPlayerSP lines 640-643: landing disables flight outside spectator mode
        if self.on_ground && self.is_flying && !self.is_spectator {
            self.is_flying = false;
        }

        // EntityPlayer.onUpdate() lines 283-288: clamp horizontal world coordinates
        let clamped_x = self.pos_x.clamp(-WORLD_POS_CLAMP, WORLD_POS_CLAMP);
        let clamped_z = self.pos_z.clamp(-WORLD_POS_CLAMP, WORLD_POS_CLAMP);
        if clamped_x != self.pos_x || clamped_z != self.pos_z {
            self.set_position(clamped_x, self.pos_y, clamped_z);
        }
    }

    /// Exact vanilla 1.8.9 `EntityPlayerSP.onLivingUpdate` (`EntityPlayerSP.java:496-584`)
    /// sprint timers and transitions while mounted (`is_riding == true`) or sleeping, where
    /// normal walking movement is skipped but `super.onUpdate()` still advances player timers.
    pub fn tick_riding_or_sleeping_timers(&mut self, input: PlayerInput) {
        if self.sprinting_ticks_left > 0 {
            self.sprinting_ticks_left -= 1;
            if self.sprinting_ticks_left == 0 {
                self.set_sprinting(false);
            }
        }
        if self.sprint_toggle_timer > 0 {
            self.sprint_toggle_timer -= 1;
        }
        if self.sleeping {
            self.prev_input_sneak = false;
            self.prev_input_forward = 0.0;
            if self.sprinting {
                self.set_sprinting(false);
            }
            return;
        }
        let prev_sneak = self.prev_input_sneak;
        let sprint_threshold: f32 = 0.8;
        let prev_forward_high = self.prev_input_forward >= sprint_threshold;
        let mut input_forward: f32 = 0.0;
        if input.forward {
            input_forward += 1.0;
        }
        if input.backward {
            input_forward -= 1.0;
        }
        if input.sneak {
            input_forward = (input_forward as f64 * 0.3) as f32;
        }
        self.prev_input_sneak = input.sneak;
        self.prev_input_forward = input_forward;

        let has_enough_food = (self.food_level as f32) > 6.0_f32 || self.allow_flying;
        if self.on_ground
            && !prev_sneak
            && !prev_forward_high
            && input_forward >= sprint_threshold
            && !self.sprinting
            && has_enough_food
            && !input.using_item
            && !self.has_blindness
        {
            if self.sprint_toggle_timer == 0 && !input.sprint {
                self.sprint_toggle_timer = 7;
            } else {
                self.set_sprinting(true);
            }
        }
        if !self.sprinting
            && input_forward >= sprint_threshold
            && has_enough_food
            && !input.using_item
            && !self.has_blindness
            && input.sprint
        {
            self.set_sprinting(true);
        }
        if self.sprinting && (input_forward < sprint_threshold || self.is_collided_horizontally || !has_enough_food) {
            self.set_sprinting(false);
        }
    }

    /// Advances the player physics simulation by one 50 ms tick while injecting `extra_solid_aabbs`
    /// (such as solid `EntityBoat.getCollisionBoundingBox()` AABBs, `EntityBoat.java:58-60` &
    /// `World.java:1185`) into normal `moveEntity` collision on all 6 faces.
    pub fn tick_with_extra_aabbs<W: PhysicsWorld + ?Sized>(
        &mut self,
        input: PlayerInput,
        world: &W,
        extra_solid_aabbs: &[Aabb],
    ) {
        let wrapped = ExtraAabbWorld::new(world, extra_solid_aabbs);
        self.tick(input, &wrapped);
    }

    /// `EntityLivingBase.onLivingUpdate()` (lines 1401-1474).
    fn living_update(&mut self, input_strafe: f32, input_forward: f32, input_jump: bool, world: &dyn PhysicsWorld) {
        if self.jump_ticks > 0 {
            self.jump_ticks -= 1;
        }

        // Exact 1.8.9 0.005 velocity deadzone clamp (lines 1422-1432)
        if self.motion_x.abs() < VELOCITY_DEADZONE {
            self.motion_x = 0.0;
        }
        if self.motion_y.abs() < VELOCITY_DEADZONE {
            self.motion_y = 0.0;
        }
        if self.motion_z.abs() < VELOCITY_DEADZONE {
            self.motion_z = 0.0;
        }

        // EntityLivingBase.onLivingUpdate() (lines 1435-1444) & EntityPlayer.isMovementBlocked() (lines 393-395)
        if self.sleeping {
            self.move_strafing = 0.0;
            self.move_forward = 0.0;
            self.is_jumping = false;
        } else {
            // EntityPlayerSP.updateEntityActionState()
            self.move_strafing = input_strafe;
            self.move_forward = input_forward;
            self.is_jumping = input_jump;
        }

        // Jump / liquid swim-up (lines 1448-1459)
        if self.is_jumping {
            if self.in_water {
                self.motion_y += 0.03999999910593033;
            } else if self.is_in_lava(world) {
                self.motion_y += 0.03999999910593033;
            } else if self.on_ground && self.jump_ticks == 0 {
                self.jump();
                self.jump_ticks = 10;
            }
        } else {
            self.jump_ticks = 0;
        }

        // Travel (lines 1463-1466)
        self.move_strafing *= 0.98_f32;
        self.move_forward *= 0.98_f32;
        self.player_move_entity_with_heading(self.move_strafing, self.move_forward, world);
    }

    /// `EntityLivingBase.jump()` (lines 1095-1112).
    pub fn jump(&mut self) {
        // 0.42F widened to f64 = 0.41999998688697815
        self.motion_y = 0.42_f32 as f64;
        if self.jump_boost_level != 0 {
            self.motion_y += ((self.jump_boost_level as f32) * 0.1_f32) as f64;
        }
        if self.sprinting {
            let yaw_rad = self.yaw * 0.017453292_f32;
            self.motion_x -= (jmath::sin(yaw_rad) * 0.2_f32) as f64;
            self.motion_z += (jmath::cos(yaw_rad) * 0.2_f32) as f64;
        }
        self.is_air_borne = true;
    }

    /// `EntityPlayer.moveEntityWithHeading` wrapper handling creative flight (lines 1286-1302).
    fn player_move_entity_with_heading(&mut self, strafe: f32, forward: f32, world: &dyn PhysicsWorld) {
        if self.is_flying && !self.is_riding {
            let saved_motion_y = self.motion_y;
            let saved_jmf = self.jump_movement_factor;
            self.jump_movement_factor = self.fly_speed * if self.sprinting { 2.0_f32 } else { 1.0_f32 };
            self.move_entity_with_heading(strafe, forward, world);
            self.motion_y = saved_motion_y * 0.6;
            self.jump_movement_factor = saved_jmf;
        } else {
            self.move_entity_with_heading(strafe, forward, world);
        }
    }

    /// `EntityLivingBase.moveEntityWithHeading(float strafe, float forward)` (lines 1122-1244).
    pub fn move_entity_with_heading(&mut self, strafe: f32, forward: f32, world: &dyn PhysicsWorld) {
        if !self.in_water || self.is_flying {
            if !self.is_in_lava(world) || self.is_flying {
                let mut friction: f32 = 0.91;
                if self.on_ground {
                    friction = world.block_slipperiness(
                        jmath::floor_double(self.pos_x),
                        jmath::floor_double(self.bb.min_y) - 1,
                        jmath::floor_double(self.pos_z),
                    ) * 0.91_f32;
                }

                let f = 0.16277136_f32 / (friction * friction * friction);
                let accel = if self.on_ground {
                    self.ai_move_speed() * f
                } else {
                    self.jump_movement_factor
                };

                self.move_flying(strafe, forward, accel);

                friction = 0.91;
                if self.on_ground {
                    friction = world.block_slipperiness(
                        jmath::floor_double(self.pos_x),
                        jmath::floor_double(self.bb.min_y) - 1,
                        jmath::floor_double(self.pos_z),
                    ) * 0.91_f32;
                }

                if self.is_on_ladder(world) {
                    let max_speed = 0.15_f32 as f64;
                    self.motion_x = self.motion_x.clamp(-max_speed, max_speed);
                    self.motion_z = self.motion_z.clamp(-max_speed, max_speed);
                    self.fall_distance = 0.0;
                    if self.motion_y < -0.15 {
                        self.motion_y = -0.15;
                    }
                    if self.is_sneaking() && self.motion_y < 0.0 {
                        self.motion_y = 0.0;
                    }
                }

                self.move_entity(self.motion_x, self.motion_y, self.motion_z, world);

                if self.is_collided_horizontally && self.is_on_ladder(world) {
                    self.motion_y = 0.2;
                }

                if !world.is_chunk_loaded(self.pos_x as i32, self.pos_z as i32) {
                    if self.pos_y > 0.0 {
                        self.motion_y = -0.1;
                    } else {
                        self.motion_y = 0.0;
                    }
                } else {
                    self.motion_y -= 0.08;
                }

                self.motion_y *= 0.9800000190734863;
                self.motion_x *= friction as f64;
                self.motion_z *= friction as f64;
            } else {
                // Lava movement (lines 1203-1214)
                let start_y = self.pos_y;
                self.move_flying(strafe, forward, 0.02_f32);
                self.move_entity(self.motion_x, self.motion_y, self.motion_z, world);
                self.motion_x *= 0.5;
                self.motion_y *= 0.5;
                self.motion_z *= 0.5;
                self.motion_y -= 0.02;
                if self.is_collided_horizontally
                    && self.is_offset_position_in_liquid(
                        self.motion_x,
                        self.motion_y + 0.6000000238418579 - self.pos_y + start_y,
                        self.motion_z,
                        world,
                    )
                {
                    self.motion_y = 0.30000001192092896;
                }
            }
        } else {
            // Water movement (lines 1216-1241)
            let start_y = self.pos_y;
            let mut water_drag: f32 = 0.8;
            let mut water_accel: f32 = 0.02;
            let mut depth_strider = self.depth_strider_level as f32;
            if depth_strider > 3.0_f32 {
                depth_strider = 3.0_f32;
            }
            if !self.on_ground {
                depth_strider *= 0.5_f32;
            }
            if depth_strider > 0.0_f32 {
                water_drag += (0.54600006_f32 - water_drag) * depth_strider / 3.0_f32;
                water_accel += (self.ai_move_speed() * 1.0_f32 - water_accel) * depth_strider / 3.0_f32;
            }

            self.move_flying(strafe, forward, water_accel);
            self.move_entity(self.motion_x, self.motion_y, self.motion_z, world);
            self.motion_x *= water_drag as f64;
            self.motion_y *= 0.800000011920929;
            self.motion_z *= water_drag as f64;
            self.motion_y -= 0.02;
            if self.is_collided_horizontally
                && self.is_offset_position_in_liquid(
                    self.motion_x,
                    self.motion_y + 0.6000000238418579 - self.pos_y + start_y,
                    self.motion_z,
                    world,
                )
            {
                self.motion_y = 0.30000001192092896;
            }
        }
    }

    /// `Entity.moveFlying(float strafe, float forward, float friction)` (lines 852-868).
    pub fn move_flying(&mut self, strafe: f32, forward: f32, friction: f32) {
        crate::movement::accelerate(
            &mut self.motion_x,
            &mut self.motion_z,
            self.yaw,
            strafe,
            forward,
            friction,
        );
    }

    /// `Entity.isOffsetPositionInLiquid` (lines 363-370): returns true when the offset AABB
    /// has no solid block collisions and no liquid overlap.
    fn is_offset_position_in_liquid(&self, dx: f64, dy: f64, dz: f64, world: &dyn PhysicsWorld) -> bool {
        crate::movement::clear_of_blocks_and_liquid(self.bb.offset(dx, dy, dz), world)
    }

    /// `Entity.moveEntity(double x, double y, double z)` (lines 372-575).
    ///
    /// Implements exact 1.8.9 cobweb slow, 0.05-step sneak edge-clamping, strict
    /// **Y -> X -> Z** AABB collision resolution, full two-path `stepHeight` comparison,
    /// collision flags, and velocity zeroing.
    pub fn move_entity(&mut self, mut x: f64, mut y: f64, mut z: f64, world: &dyn PhysicsWorld) {
        if self.no_clip {
            self.bb = self.bb.offset(x, y, z);
            self.reset_position_to_bb();
            return;
        }

        // Cobweb slow (lines 381-389)
        if self.is_in_web {
            self.is_in_web = false;
            x *= 0.25;
            y *= 0.05000000074505806;
            z *= 0.25;
            self.motion_x = 0.0;
            self.motion_y = 0.0;
            self.motion_z = 0.0;
        }

        let mut orig_x = x;
        let orig_y = y;
        let mut orig_z = z;

        let mut scratch = Vec::new();

        // Sneak edge-clamping (lines 394-441)
        let sneak_clamp = self.on_ground && self.is_sneaking();
        if sneak_clamp {
            let step = 0.05_f64;

            while x != 0.0 && is_bb_empty(world, self.bb.offset(x, -1.0, 0.0), &mut scratch) {
                if x < step && x >= -step {
                    x = 0.0;
                } else if x > 0.0 {
                    x -= step;
                } else {
                    x += step;
                }
                orig_x = x;
            }

            while z != 0.0 && is_bb_empty(world, self.bb.offset(0.0, -1.0, z), &mut scratch) {
                if z < step && z >= -step {
                    z = 0.0;
                } else if z > 0.0 {
                    z -= step;
                } else {
                    z += step;
                }
                orig_z = z;
            }

            while x != 0.0 && z != 0.0 && is_bb_empty(world, self.bb.offset(x, -1.0, z), &mut scratch) {
                if x < step && x >= -step {
                    x = 0.0;
                } else if x > 0.0 {
                    x -= step;
                } else {
                    x += step;
                }
                orig_x = x;

                if z < step && z >= -step {
                    z = 0.0;
                } else if z > 0.0 {
                    z -= step;
                } else {
                    z += step;
                }
                orig_z = z;
            }
        }

        [x, y, z] =
            crate::movement::resolve_with_step(&mut self.bb, [x, y, z], self.step_height, self.on_ground, world);

        // Rest / collision flags (Entity.java lines 546-618)
        self.reset_position_to_bb();
        self.is_collided_horizontally = orig_x != x || orig_z != z;
        self.is_collided_vertically = orig_y != y;
        self.on_ground = self.is_collided_vertically && orig_y < 0.0;
        self.is_collided = self.is_collided_horizontally || self.is_collided_vertically;

        let under_x = jmath::floor_double(self.pos_x);
        let mut under_y = jmath::floor_double(self.pos_y - 0.20000000298023224);
        let under_z = jmath::floor_double(self.pos_z);
        // Entity.java:556-562: when block at (posX, posY - 0.2, posZ) is air, fall back to
        // (under_y - 1) if the block below is a fence, wall, or fence gate.
        let under_is_air = match world.is_air_at(under_x, under_y, under_z) {
            Some(air) => air,
            None => {
                scratch.clear();
                let cell_query = Aabb::from_raw(
                    under_x as f64 + 0.001,
                    under_y as f64 + 0.001,
                    under_z as f64 + 0.001,
                    (under_x + 1) as f64 - 0.001,
                    (under_y + 1) as f64 - 0.001,
                    (under_z + 1) as f64 - 0.001,
                );
                world.collect_block_aabbs(cell_query, &mut scratch);
                !scratch.iter().any(|b| jmath::floor_double(b.min_y) == under_y)
            }
        };
        if under_is_air {
            let below_is_fence_like = match world.is_fence_like_at(under_x, under_y - 1, under_z) {
                Some(fence_like) => fence_like,
                None => {
                    scratch.clear();
                    let below_query = Aabb::from_raw(
                        under_x as f64 + 0.001,
                        (under_y - 1) as f64 + 0.001,
                        under_z as f64 + 0.001,
                        (under_x + 1) as f64 - 0.001,
                        under_y as f64 + 0.5,
                        (under_z + 1) as f64 - 0.001,
                    );
                    world.collect_block_aabbs(below_query, &mut scratch);
                    scratch
                        .iter()
                        .any(|b| jmath::floor_double(b.min_y) == under_y - 1 && (b.max_y - b.min_y) > 1.0)
                }
            };
            if below_is_fence_like {
                under_y -= 1;
            }
        }
        let on_slime = world.block_slipperiness(under_x, under_y, under_z) == SLIME_SLIPPERINESS;

        // EntityLivingBase.updateFallState() (lines 149-171) -> Entity.updateFallState() (lines 704-718)
        // -> Block.onFallenUpon / BlockSlime.onFallenUpon (BlockSlime.java lines 24-30)
        self.last_fall_damage = 0.0;
        if !self.in_water {
            self.handle_water_movement(world);
        }
        if self.on_ground {
            if self.fall_distance > 0.0_f32 {
                let surface = if on_slime {
                    FallLandingSurface::SlimeBlock
                } else {
                    FallLandingSurface::Solid
                };
                let jump_boost_amp = if self.jump_boost_level != 0 {
                    Some(self.jump_boost_level - 1)
                } else {
                    None
                };
                self.last_fall_damage = compute_fall_damage(
                    self.fall_distance,
                    jump_boost_amp,
                    surface,
                    self.is_sneaking(),
                    self.allow_flying,
                );
                self.fall_distance = 0.0;
            }
        } else if y < 0.0 {
            self.fall_distance = (self.fall_distance as f64 - y) as f32;
        }

        if orig_x != x {
            self.motion_x = 0.0;
        }
        if orig_z != z {
            self.motion_z = 0.0;
        }
        // Block.onLanded / BlockSlime.onLanded (Entity.java lines 573-575, BlockSlime.java lines 33-39)
        if orig_y != y {
            if on_slime && !self.is_sneaking() {
                if self.motion_y < 0.0 {
                    self.motion_y = -self.motion_y;
                }
            } else {
                self.motion_y = 0.0;
            }
        }

        // Block.onEntityCollidedWithBlock(World, BlockPos, Entity) (Entity.java lines 577-587)
        // Guarded by EntityPlayer.canTriggerWalking() (`!self.is_flying`), `!sneak_clamp`, and `!self.is_riding`.
        // BlockSlime walking slowdown (BlockSlime.java lines 42-50)
        if on_slime
            && self.on_ground
            && !self.is_flying
            && !sneak_clamp
            && !self.is_riding
            && !self.is_sneaking()
            && self.motion_y.abs() < 0.1
        {
            let slime_drag = 0.4 + self.motion_y.abs() * 0.2;
            self.motion_x *= slime_drag;
            self.motion_z *= slime_drag;
        }

        // Entity.doBlockCollisions() (Entity.java lines 652-674):
        // - BlockWeb.onEntityCollidedWithBlock -> EntityPlayer.setInWeb()
        // - BlockSoulSand.onEntityCollidedWithBlock -> motionX *= 0.4; motionZ *= 0.4
        let contracted = self.bb.contract(0.001, 0.001, 0.001);
        if world.is_in_web(contracted) {
            self.set_in_web();
        }
        let min_cx = jmath::floor_double(self.bb.min_x + 0.001);
        let min_cy = jmath::floor_double(self.bb.min_y + 0.001);
        let min_cz = jmath::floor_double(self.bb.min_z + 0.001);
        let max_cx = jmath::floor_double(self.bb.max_x - 0.001);
        let max_cy = jmath::floor_double(self.bb.max_y - 0.001);
        let max_cz = jmath::floor_double(self.bb.max_z - 0.001);
        if min_cx <= max_cx && min_cy <= max_cy && min_cz <= max_cz {
            let mut has_unknown_cell = false;
            for bx in min_cx..=max_cx {
                for by in min_cy..=max_cy {
                    for bz in min_cz..=max_cz {
                        match world.is_soul_sand_at(bx, by, bz) {
                            Some(true) => {
                                self.motion_x *= 0.4;
                                self.motion_z *= 0.4;
                            }
                            Some(false) => {}
                            None => {
                                has_unknown_cell = true;
                            }
                        }
                    }
                }
            }
            if has_unknown_cell {
                scratch.clear();
                let cell_query = Aabb::from_raw(
                    min_cx as f64,
                    min_cy as f64,
                    min_cz as f64,
                    (max_cx + 1) as f64,
                    (max_cy + 1) as f64,
                    (max_cz + 1) as f64,
                );
                world.collect_block_aabbs(cell_query, &mut scratch);
                for b in &scratch {
                    let bx = jmath::floor_double(b.min_x);
                    let by = jmath::floor_double(b.min_y);
                    let bz = jmath::floor_double(b.min_z);
                    if world.is_soul_sand_at(bx, by, bz).is_none()
                        && (b.max_y - b.min_y) == SOUL_SAND_HEIGHT
                        && b.min_y == b.min_y.floor()
                        && (b.max_x - b.min_x) >= 1.0
                        && (b.max_z - b.min_z) >= 1.0
                    {
                        self.motion_x *= 0.4;
                        self.motion_z *= 0.4;
                    }
                }
            }
        }
    }
}

#[inline]
fn is_bb_empty(world: &dyn PhysicsWorld, query: Aabb, scratch: &mut Vec<Aabb>) -> bool {
    scratch.clear();
    world.collect_block_aabbs(query, scratch);
    scratch.is_empty()
}

#[cfg(test)]
mod tests;
