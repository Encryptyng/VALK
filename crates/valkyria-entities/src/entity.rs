//! Tracked entity state, vanilla 1.8.9 fixed-point conversions, dimensions, and 3-tick interpolation.

use glam::DVec3;
use valkyria_core::Aabb;

/// Vanilla 1.8.9 fixed-point position divisor (`1/32` block units).
pub const FIXED_POINT_SCALE: f64 = 32.0;

/// Vanilla 1.8.9 packet velocity divisor (`S12PacketEntityVelocity` / `S0EPacketSpawnObject` / `S0FPacketSpawnMob`).
pub const VELOCITY_SCALE: f64 = 8000.0;

/// Vanilla 1.8.9 `Entity.getCollisionBorderSize()` (`0.1F`), expanded on every axis during entity raycasting.
pub const COLLISION_BORDER_SIZE: f32 = 0.1;

/// Vanilla 1.8.9 client position/rotation interpolation step count (`setPositionAndRotation2(..., 3, ...)`).
pub const VANILLA_INTERP_STEPS: u8 = 3;

/// Vanilla 1.8.9 arm swing duration in ticks (`EntityLivingBase.getArmSwingAnimationEnd()`).
const ARM_SWING_DURATION: f32 = 6.0;

/// Vanilla 1.8.9 Slime / MagmaCube per-size hitbox unit (`EntitySlime.setSlimeSize`: `0.51000005F * size`).
pub const SLIME_SIZE_UNIT: f32 = 0.51000005;

/// Vanilla 1.8.9 baby mob hitbox scale factor (`EntityAgeable.setScaleForAge` / `EntityZombie.setChildSize`).
pub const BABY_SCALE: f32 = 0.5;

/// Vanilla 1.8.9 `EntityFireball.getCollisionBorderSize()` (`1.0F`, used by Ghast LargeFireball).
pub const FIREBALL_COLLISION_BORDER_SIZE: f32 = 1.0;

/// Vanilla 1.8.9 `EntityItemFrame.getCollisionBorderSize()` (`0.0F`).
pub const ITEM_FRAME_COLLISION_BORDER_SIZE: f32 = 0.0;

/// Vanilla 1.8.9 projectile-vs-entity raytrace expansion (`0.3F`, used by
/// `EntityArrow.onUpdate`, `EntityThrowable.onUpdate`, `EntityFireball.onUpdate`, and `EntityFishHook.onUpdate`).
pub const PROJECTILE_COLLISION_BORDER_SIZE: f32 = 0.3;

/// Convert a 1.8.9 signed angle byte (`-128..=127`) to degrees (`yaw * 360 / 256.0F`).
#[inline]
pub fn angle_byte_to_deg(angle_byte: i8) -> f32 {
    ((angle_byte as i32) * 360) as f32 / 256.0
}

/// Convert a 1.8.9 fixed-point `1/32`-block coordinate to world-space `f64`.
#[inline]
pub fn fixed_to_world(fixed: i32) -> f64 {
    fixed as f64 / FIXED_POINT_SCALE
}

/// Wrap an angle delta in degrees to `[-180.0, 180.0)`, matching `EntityOtherPlayerMP.onLivingUpdate` / `MathHelper.wrapAngleTo180_double`.
#[inline]
pub fn wrap_angle_delta_f64(mut delta: f64) -> f64 {
    if !delta.is_finite() {
        return 0.0;
    }
    while delta < -180.0 {
        delta += 360.0;
    }
    while delta >= 180.0 {
        delta -= 360.0;
    }
    delta
}

/// Wrap an angle delta in degrees to `[-180.0, 180.0)`, matching vanilla 1.8.9
/// `MathHelper.wrapAngleTo180_float` / `RendererLivingEntity.interpolateRotation`.
#[inline]
pub fn wrap_angle_delta_f32(mut delta: f32) -> f32 {
    if !delta.is_finite() {
        return 0.0;
    }
    while delta < -180.0 {
        delta += 360.0;
    }
    while delta >= 180.0 {
        delta -= 360.0;
    }
    delta
}

/// Shortest-arc render interpolation between `prev` and `cur` angles in degrees,
/// matching vanilla 1.8.9 `RendererLivingEntity.interpolateRotation(float, float, float)`.
#[inline]
pub fn interpolate_angle(prev: f32, cur: f32, partial_ticks: f32) -> f32 {
    prev + partial_ticks * wrap_angle_delta_f32(cur - prev)
}

/// Kind of entity tracked by the client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EntityKind {
    /// Remote player (`S0CPacketSpawnPlayer`).
    Player { uuid: [u8; 16], name: String },
    /// Living mob (`S0FPacketSpawnMob`), identified by vanilla 1.8.9 `EntityList` numeric ID.
    Mob(u8),
    /// Non-living object/vehicle/projectile (`S0EPacketSpawnObject`), identified by 1.8.9 object type ID.
    Object(u8),
    /// Dropped item (`S0EPacketSpawnObject` type 2 -> `EntityItem`).
    Item,
    /// Experience orb (`S11PacketSpawnExperienceOrb` -> `EntityXPOrb`).
    XpOrb,
    /// Hanging painting (`S10PacketSpawnPainting` -> `EntityPainting`).
    Painting { title: String, direction: u8 },
    /// Global lightning bolt (`S2CPacketSpawnGlobalEntity` type 1 -> `EntityLightningBolt`).
    Lightning,
}

/// Return vanilla 1.8.9 default `(width, height)` in blocks for an `S0EPacketSpawnObject` type ID,
/// verified 1-to-1 against `NetHandlerPlayClient.handleSpawnObject` and each entity's `setSize`.
#[inline]
pub const fn object_dimensions(obj_type: u8) -> (f32, f32) {
    match obj_type {
        1 => (1.5, 0.6),             // EntityBoat
        2 => (0.25, 0.25),           // EntityItem
        10 => (0.98, 0.7),           // EntityMinecart
        50 => (0.98, 0.98),          // EntityTNTPrimed
        51 => (2.0, 2.0),            // EntityEnderCrystal
        60 => (0.5, 0.5),            // EntityArrow
        61 => (0.25, 0.25),          // EntitySnowball (EntityThrowable)
        62 => (0.25, 0.25),          // EntityEgg (EntityThrowable)
        63 => (1.0, 1.0),            // EntityLargeFireball (EntityFireball)
        64 => (0.3125, 0.3125),      // EntitySmallFireball
        65 => (0.25, 0.25),          // EntityEnderPearl (EntityThrowable)
        66 => (0.3125, 0.3125),      // EntityWitherSkull
        70 => (0.98, 0.98),          // EntityFallingBlock
        71 => (0.5, 0.5),            // EntityItemFrame (EntityHanging default 0.5x0.5)
        72 => (0.25, 0.25),          // EntityEnderEye
        73 => (0.25, 0.25),          // EntityPotion (EntityThrowable)
        75 => (0.25, 0.25),          // EntityExpBottle (EntityThrowable)
        76 => (0.25, 0.25),          // EntityFireworkRocket
        77 => (0.375, 0.5),          // EntityLeashKnot (BB +-0.1875 XZ, +-0.25 Y)
        78 => (0.5, 1.975),          // EntityArmorStand
        90 => (0.25, 0.25),          // EntityFishHook
        _ => (0.5, 0.5),
    }
}

/// Return vanilla 1.8.9 default `(width, height)` in blocks for an [`EntityKind`].
pub fn default_dimensions(kind: &EntityKind) -> (f32, f32) {
    match kind {
        EntityKind::Player { .. } => (0.6, 1.8),
        EntityKind::Item => (0.25, 0.25),
        EntityKind::XpOrb => (0.5, 0.5),
        EntityKind::Painting { .. } => (0.5, 0.5),
        EntityKind::Lightning => (0.0, 0.0),
        EntityKind::Mob(mob_type) => match mob_type {
            30 => (0.5, 1.975),              // ArmorStand (EntityList ID 30 / S0F SpawnMob)
            50 => (0.6, 1.8),                // Creeper (1.8.9 inherits Entity default 0.6x1.8)
            51 => (0.6, 1.8),                // Skeleton (1.8.9 inherits Entity default 0.6x1.8; Wither Skeleton sets 0.72x2.535)
            52 => (1.4, 0.9),                // Spider
            53 => (3.6, 10.8),               // GiantZombie (0.6*6, 1.8*6)
            54 => (0.6, 1.95),               // Zombie
            55 => (0.51000005, 0.51000005),  // Slime (default size 1)
            56 => (4.0, 4.0),                // Ghast
            57 => (0.6, 1.95),               // PigZombie
            58 => (0.6, 2.9),                // Enderman
            59 => (0.7, 0.5),                // CaveSpider
            60 => (0.4, 0.3),                // Silverfish
            61 => (0.6, 1.8),                // Blaze
            62 => (0.51000005, 0.51000005),  // MagmaCube (default size 1)
            63 => (16.0, 8.0),               // EnderDragon
            64 => (0.9, 3.5),                // WitherBoss
            65 => (0.5, 0.9),                // Bat
            66 => (0.6, 1.95),               // Witch
            67 => (0.4, 0.3),                // Endermite
            68 => (0.85, 0.85),              // Guardian
            90 => (0.9, 0.9),                // Pig
            91 => (0.9, 1.3),                // Sheep
            92 => (0.9, 1.3),                // Cow
            93 => (0.4, 0.7),                // Chicken
            94 => (0.95, 0.95),              // Squid
            95 => (0.6, 0.8),                // Wolf
            96 => (0.9, 1.3),                // Mooshroom
            97 => (0.7, 1.9),                // SnowMan
            98 => (0.6, 0.7),                // Ocelot
            99 => (1.4, 2.9),                // IronGolem
            100 => (1.4, 1.6),               // Horse
            101 => (0.6, 0.7),               // Rabbit
            120 => (0.6, 1.8),               // Villager
            _ => (0.6, 1.8),
        },
        EntityKind::Object(obj_type) => object_dimensions(*obj_type),
    }
}

/// Return vanilla 1.8.9 `(width, height)` for an `EntitySlime` / `EntityMagmaCube` of `size`
/// (`0.51000005F * size.max(1)`).
#[inline]
fn slime_dimensions(size: u8) -> (f32, f32) {
    let s = SLIME_SIZE_UNIT * size.max(1) as f32;
    (s, s)
}

/// Return vanilla 1.8.9 `(width, height)` for an [`EntityKind`] after applying optional
/// Slime/MagmaCube size scaling (`0.51000005 * size`) or baby `0.5x` scaling.
#[inline]
pub fn scaled_dimensions(kind: &EntityKind, is_baby: bool, slime_size: Option<u8>) -> (f32, f32) {
    if let EntityKind::Mob(55 | 62) = kind {
        return slime_dimensions(slime_size.unwrap_or(1));
    }
    let (w, h) = default_dimensions(kind);
    if is_baby {
        (w * BABY_SCALE, h * BABY_SCALE)
    } else {
        (w, h)
    }
}

/// Return vanilla 1.8.9 `EntityPainting.EnumArt` `(width_px, height_px)` dimensions in pixels
/// (`EntityPainting.java`). Unknown titles fall back to `"Kebab"` (`16 x 16`).
#[inline]
pub fn painting_motive_pixels(title: &str) -> (u32, u32) {
    match title {
        "Kebab" | "Aztec" | "Alban" | "Aztec2" | "Bomb" | "Plant" | "Wasteland" => (16, 16),
        "Pool" | "Courbet" | "Sea" | "Sunset" | "Creebet" => (32, 16),
        "Wanderer" | "Graham" => (16, 32),
        "Match" | "Bust" | "Stage" | "Void" | "SkullAndRoses" | "Wither" => (32, 32),
        "Fighters" => (64, 32),
        "Pointer" | "Pigscene" | "BurningSkull" => (64, 64),
        "Skeleton" | "DonkeyKong" => (64, 48),
        _ => (16, 16),
    }
}

/// Compute exact vanilla 1.8.9 `EntityHanging.updateBoundingBox()` (`EntityHanging.java:41-76`)
/// world center `(x, y, z)` for a hanging entity (Painting or ItemFrame) attached at integer
/// block position `(bx, by, bz)` with pixel dimensions `(width_px, height_px)` and horizontal
/// facing `dir` (`0=South/+Z, 1=West/-X, 2=North/-Z, 3=East/+X`).
#[inline]
pub fn hanging_center_pos(bx: i32, by: i32, bz: i32, width_px: u32, height_px: u32, dir: u8) -> [f64; 3] {
    let d4 = if width_px % 32 == 0 { 0.5 } else { 0.0 };
    let d5 = if height_px % 32 == 0 { 0.5 } else { 0.0 };
    let (fx, fz) = match dir & 3 {
        0 => (0.0, 1.0),  // South (+Z)
        1 => (-1.0, 0.0), // West (-X)
        2 => (0.0, -1.0), // North (-Z)
        _ => (1.0, 0.0),  // East (+X)
    };
    // EnumFacing.rotateYCCW()
    let (ccw_x, ccw_z) = match dir & 3 {
        0 => (1.0, 0.0),  // South -> East
        1 => (0.0, 1.0),  // West -> South
        2 => (-1.0, 0.0), // North -> West
        _ => (0.0, -1.0), // East -> North
    };
    [
        bx as f64 + 0.5 - fx * 0.46875 + d4 * ccw_x,
        by as f64 + 0.5 + d5,
        bz as f64 + 0.5 - fz * 0.46875 + d4 * ccw_z,
    ]
}

/// Compute exact vanilla 1.8.9 `EntityHanging.updateBoundingBox()` (`EntityHanging.java:62-75`)
/// wall-aligned thin half-extents `(hx, hy, hz)` in blocks (`width/32`, `height/32`, `1/32` along facing axis).
#[inline]
pub fn hanging_half_extents(width_px: u32, height_px: u32, dir: u8) -> (f64, f64, f64) {
    let w = width_px as f64;
    let h = height_px as f64;
    let (hx, hz) = if matches!(dir & 3, 0 | 2) {
        // Z axis (South / North): thin along Z (1/32 = 0.03125)
        (w / 32.0, 1.0 / 32.0)
    } else {
        // X axis (West / East): thin along X (1/32 = 0.03125)
        (1.0 / 32.0, w / 32.0)
    };
    (hx, h / 32.0, hz)
}

/// Client-side tracked entity matching vanilla 1.8.9 server position accumulation and 3-tick interpolation.
#[derive(Debug, Clone, PartialEq)]
pub struct TrackedEntity {
    pub id: i32,
    pub kind: EntityKind,
    /// State of EntityDragonPart hitboxes. Allocated only for mob 63.
    pub(crate) dragon: Option<Box<crate::dragon::TrackedDragon>>,
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub prev_x: f64,
    pub prev_y: f64,
    pub prev_z: f64,
    /// Exact 1.8.9 fixed-point server position (`serverPosX/Y/Z` in `1/32` block units).
    pub server_pos_fixed: [i32; 3],
    pub vx: f64,
    pub vy: f64,
    pub vz: f64,
    /// Vanilla 1.8.9 `EntityFireball` per-tick acceleration vector (`accelerationX/Y/Z` = normalized `S0E` speed * `0.1`).
    pub accel_x: f64,
    pub accel_y: f64,
    pub accel_z: f64,
    /// Cached client motion for `EntityFishHook` (`clientMotionX/Y/Z`, restored on `setPositionAndRotation2`).
    pub client_vx: f64,
    pub client_vy: f64,
    pub client_vz: f64,
    pub yaw: f32,
    pub pitch: f32,
    pub head_yaw: f32,
    pub prev_yaw: f32,
    pub prev_pitch: f32,
    pub prev_head_yaw: f32,
    /// Vanilla 1.8.9 body yaw (`EntityLivingBase.renderYawOffset`).
    pub render_yaw_offset: f32,
    /// Previous-tick body yaw (`EntityLivingBase.prevRenderYawOffset`).
    pub prev_render_yaw_offset: f32,
    pub width: f32,
    pub height: f32,
    pub on_ground: bool,
    /// `true` when this entity currently has ANY mounted rider (used for nametag suppression & `S18` boat snap).
    pub is_ridden: bool,
    /// `true` ONLY when the LOCAL player is currently riding this vehicle (`!EntityBoat.isBoatEmpty`,
    /// `NetHandlerPlayClient.java:748-757`).
    pub is_locally_ridden: bool,
    /// `true` when this entity is currently riding another entity/vehicle (used to suppress limb swing
    /// and apply `±85°` mounted head-to-body clamp matching `RendererLivingEntity.doRender`).
    pub is_riding: bool,
    /// Vanilla `EntityArrow.inGround` client-side block impact state (`EntityArrow.java:34, 157-186`).
    pub in_ground: bool,
    /// Block coordinates & block state an embedded `EntityArrow` is stuck in (unsticks if state changes).
    pub in_tile_pos: Option<[i32; 3]>,
    pub in_tile_state: u16,
    /// Vanilla `EntityArrow.arrowShake` (`7` down to `0` after sticking in a block).
    pub arrow_shake: u8,
    /// Client-side `EntityBodyHelper.rotationTickCounter` for vanilla 1.8.9 mob body-yaw alignment.
    pub body_rotation_tick_counter: i32,
    /// Client-side `EntityBodyHelper.prevRenderHeadYaw` for vanilla 1.8.9 mob body-yaw alignment.
    pub prev_render_head_yaw: f32,
    /// Object-specific spawn data from `S0EPacketSpawnObject.data` (e.g. falling block state, shooter EID, painting facing).
    pub object_data: i32,
    /// Painting motive title from `S10PacketSpawnPainting` (`None` for non-paintings).
    pub painting_title: Option<String>,
    /// Painting horizontal facing direction `0..=3` (`0`=South/+Z, `1`=West/-X, `2`=North/-Z, `3`=East/+X).
    pub painting_direction: u8,
    pub sneaking: bool,
    pub sprinting: bool,
    pub burning: bool,
    pub invisible: bool,
    pub using_item: bool,
    /// `true` once the entity has died (`Entity.isDead` / `S19PacketEntityStatus` Death `3`), excluding it from raycasting.
    pub is_dead: bool,
    /// `true` if this entity is a spectator player (`EntitySelectors.NOT_SPECTATING`), excluding it from raycasting.
    pub is_spectator: bool,
    /// Bed block coordinates while a remote player is sleeping (`S0A UseBed`, cleared on `S0B/S0A` animation `2`),
    /// driving exact `RenderPlayer.rotateCorpse` horizontal sleeping orientation.
    pub sleeping_bed_pos: Option<[i32; 3]>,
    /// `true` for blue/invulnerable `EntityWitherSkull` (`DataWatcher` index `10 == 1`, motion factor `0.73F` instead of `0.95F`).
    pub wither_skull_invulnerable: bool,
    /// Synced custom name tag from `DataWatcher` index `2` (`None` when unset/empty).
    pub custom_name: Option<String>,
    /// Synced always-render-nametag flag from `DataWatcher` index `3`.
    pub custom_name_visible: bool,
    /// Per-entity monotonic mutation generation stamped on spawn or `EntityStore::get_mut`/`iter_mut`,
    /// so steady-state entity caches stay valid when unrelated hub holograms/entities update!
    pub meta_gen: u32,
    /// Held item ID (`0` when empty, populated from `S0CPacketSpawnPlayer.current_item` or `S04PacketEntityEquipment` slot `0`).
    pub held_item_id: i16,
    /// Baby flag from `DataWatcher` index `12` (`0.5x` hitbox/render scale).
    pub is_baby: bool,
    /// Per-entity lifetime tick counter incremented every 20 Hz tick (used for PrimedTNT fuse, dropped item bobbing, etc.).
    pub age_ticks: u32,
    pub hurt_time: u8,
    /// Current arm swing animation progress in `[0.0, 1.0)` (`EntityLivingBase.swingProgress`).
    pub swing_progress: f32,
    /// Previous-tick arm swing animation progress (`EntityLivingBase.prevSwingProgress`).
    pub prev_swing_progress: f32,
    /// Current arm swing tick counter (`EntityLivingBase.swingProgressInt`, `-1..6`).
    pub swing_progress_int: i8,
    /// `true` while an arm swing animation is actively progressing (`EntityLivingBase.isSwingInProgress`).
    pub is_swinging: bool,
    /// Accumulated walk cycle phase (`EntityLivingBase.limbSwing`).
    pub limb_swing: f32,
    /// Smoothed horizontal movement amplitude (`EntityLivingBase.limbSwingAmount`).
    pub limb_swing_amount: f32,
    /// Previous-tick limb swing amplitude (`EntityLivingBase.prevLimbSwingAmount`).
    pub prev_limb_swing_amount: f32,
    /// Remaining vanilla client interpolation ticks (`otherPlayerMPPosRotationIncrements` / `newPosRotationIncrements`).
    pub interp_steps: u8,
    /// Interpolation target coordinates (set by `setPositionAndRotation2`).
    pub target_x: f64,
    pub target_y: f64,
    pub target_z: f64,
    /// Interpolation target rotation (set by `setPositionAndRotation2`).
    pub target_yaw: f32,
    pub target_pitch: f32,
    /// Remaining smooth interpolation ticks for `S19PacketEntityHeadLook` (`head_yaw`).
    pub head_yaw_interp_steps: u8,
    /// Interpolation target head yaw in degrees (set by `S19PacketEntityHeadLook`).
    pub target_head_yaw: f32,
    /// Vanilla 1.8.9 `EntityLightningBolt.lightningState` (`2` down to `< 0`; bolt renders only while `>= 0`).
    pub lightning_state: i8,
    /// Vanilla 1.8.9 `EntityLightningBolt.boltLivingTime` (`1..=3` remaining re-flashes; expires at `0` when `lightning_state < 0`).
    pub bolt_living_time: i8,
    /// Vanilla 1.8.9 `EntityLightningBolt.boltVertex` stable random geometry seed for the current flash.
    pub bolt_vertex: u64,
}

impl TrackedEntity {
    /// Construct a new entity at the given 1.8.9 fixed-point position and rotation.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        id: i32,
        kind: EntityKind,
        x_fixed: i32,
        y_fixed: i32,
        z_fixed: i32,
        yaw: f32,
        pitch: f32,
        head_yaw: f32,
    ) -> Self {
        let x = fixed_to_world(x_fixed);
        let y = fixed_to_world(y_fixed);
        let z = fixed_to_world(z_fixed);
        let (width, height) = default_dimensions(&kind);
        let dragon = matches!(kind, EntityKind::Mob(63))
            .then(|| Box::new(crate::dragon::TrackedDragon::new([x, y, z], yaw)));
        let (painting_title, painting_direction) = match &kind {
            EntityKind::Painting { title, direction } => (Some(title.clone()), *direction & 0x03),
            _ => (None, 0),
        };
        Self {
            id,
            kind,
            dragon,
            x,
            y,
            z,
            prev_x: x,
            prev_y: y,
            prev_z: z,
            server_pos_fixed: [x_fixed, y_fixed, z_fixed],
            vx: 0.0,
            vy: 0.0,
            vz: 0.0,
            accel_x: 0.0,
            accel_y: 0.0,
            accel_z: 0.0,
            client_vx: 0.0,
            client_vy: 0.0,
            client_vz: 0.0,
            yaw,
            pitch,
            head_yaw,
            prev_yaw: yaw,
            prev_pitch: pitch,
            prev_head_yaw: head_yaw,
            render_yaw_offset: head_yaw,
            prev_render_yaw_offset: head_yaw,
            width,
            height,
            on_ground: false,
            is_ridden: false,
            is_locally_ridden: false,
            is_riding: false,
            in_ground: false,
            in_tile_pos: None,
            in_tile_state: 0,
            arrow_shake: 0,
            body_rotation_tick_counter: 0,
            prev_render_head_yaw: head_yaw,
            object_data: 0,
            painting_title,
            painting_direction,
            sneaking: false,
            sprinting: false,
            burning: false,
            invisible: false,
            using_item: false,
            is_dead: false,
            is_spectator: false,
            sleeping_bed_pos: None,
            wither_skull_invulnerable: false,
            custom_name: None,
            custom_name_visible: false,
            meta_gen: 0,
            held_item_id: 0,
            is_baby: false,
            age_ticks: 0,
            hurt_time: 0,
            swing_progress: 0.0,
            prev_swing_progress: 0.0,
            swing_progress_int: 0,
            is_swinging: false,
            limb_swing: 0.0,
            limb_swing_amount: 0.0,
            prev_limb_swing_amount: 0.0,
            interp_steps: 0,
            target_x: x,
            target_y: y,
            target_z: z,
            target_yaw: yaw,
            target_pitch: pitch,
            head_yaw_interp_steps: 0,
            target_head_yaw: head_yaw,
            lightning_state: 2,
            bolt_living_time: ((id.unsigned_abs() % 3) as i8) + 1,
            bolt_vertex: (id as u64)
                .wrapping_mul(0x9E37_79B9_7F4A_7C15)
                ^ ((x_fixed as u64).wrapping_shl(16))
                ^ (z_fixed as u64),
        }
    }

    /// Returns `true` when this `EntityKind::Lightning` bolt has finished all vanilla
    /// `EntityLightningBolt.onUpdate` flashes and must be removed (`setDead()`).
    #[inline]
    pub fn is_expired_lightning(&self) -> bool {
        matches!(self.kind, EntityKind::Lightning)
            && self.lightning_state < 0
            && self.bolt_living_time <= 0
    }

    /// Exact vanilla 1.8.9 `Entity.getEyeHeight()` for debug hitboxes (`RenderManager.renderDebugBoundingBox`)
    /// and Spectator camera attachment (`S43`).
    #[inline]
    pub fn eye_height(&self) -> f32 {
        match &self.kind {
            EntityKind::Player { .. } => {
                // Exact vanilla `EntityPlayer.getEyeHeight` (`EntityPlayer.java:1644-1655`)
                let mut h = if self.sleeping_bed_pos.is_some() {
                    0.2
                } else {
                    1.62
                };
                if self.sneaking {
                    h -= 0.08;
                }
                h
            }
            EntityKind::Object(78) => {
                // Exact vanilla `EntityArmorStand.getEyeHeight`: child `0.5 * h`, adult `0.9 * h`
                if self.is_baby {
                    self.height * 0.5
                } else {
                    self.height * 0.9
                }
            }
            EntityKind::Mob(mob_type) => match mob_type {
                51 => {
                    // Skeleton: `1.74` normal, `2.1` wither (width > 0.7)
                    if self.height > 2.0 { 2.1 } else { 1.74 }
                }
                52 => 0.65,                                   // Spider
                54 | 57 => if self.is_baby { 0.93 } else { 1.74 }, // Zombie / PigZombie
                55 | 62 => 0.625 * self.height,               // Slime / MagmaCube
                56 => 2.6,                                    // Ghast
                58 => 2.55,                                   // Enderman
                59 => 0.45,                                   // CaveSpider
                60 | 67 => 0.1,                               // Silverfish / Endermite
                65 | 94 => self.height * 0.5,                 // Bat / Squid
                66 | 120 => 1.62,                             // Witch / Villager
                95 => self.height * 0.8,                      // Wolf
                _ => self.height * 0.85,
            },
            _ => self.height * 0.85,
        }
    }

    /// World-space bounding box centered horizontally on `(x, z)` with feet at `y`,
    /// matching vanilla `Entity.setPosition(double, double, double)`.
    #[inline]
    pub fn bounding_box(&self) -> Aabb {
        self.bounding_box_at([self.x, self.y, self.z])
    }

    /// World-space bounding box centered horizontally on `(pos[0], pos[2])` with feet at `pos[1]`,
    /// or wall-aligned thin hanging AABB for `EntityPainting` and `EntityItemFrame` (`Object(71)`)
    /// matching `EntityHanging.java:41-76` and `EntityItemFrame.java:57-65`.
    #[inline]
    pub fn bounding_box_at(&self, pos: [f64; 3]) -> Aabb {
        match &self.kind {
            EntityKind::Object(71) => {
                // EntityItemFrame: 12x12 px -> half-extents 0.375 x 0.375 x 0.03125 along facing axis
                let dir = (self.object_data & 3) as u8;
                let (hx, hy, hz) = hanging_half_extents(12, 12, dir);
                Aabb::new(
                    pos[0] - hx,
                    pos[1] - hy,
                    pos[2] - hz,
                    pos[0] + hx,
                    pos[1] + hy,
                    pos[2] + hz,
                )
            }
            EntityKind::Painting { title, direction } => {
                let (w_px, h_px) = painting_motive_pixels(title);
                let (hx, hy, hz) = hanging_half_extents(w_px, h_px, *direction);
                Aabb::new(
                    pos[0] - hx,
                    pos[1] - hy,
                    pos[2] - hz,
                    pos[0] + hx,
                    pos[1] + hy,
                    pos[2] + hz,
                )
            }
            _ => {
                let half = (self.width / 2.0) as f64;
                let height = self.height as f64;
                Aabb::new(
                    pos[0] - half,
                    pos[1],
                    pos[2] - half,
                    pos[0] + half,
                    pos[1] + height,
                    pos[2] + half,
                )
            }
        }
    }

    /// Render-interpolated position between `prev_*` and current position for `partial_ticks` in `[0.0, 1.0]`.
    #[inline]
    pub fn interpolated_pos(&self, partial_ticks: f32) -> [f64; 3] {
        let pt = partial_ticks as f64;
        [
            self.prev_x + (self.x - self.prev_x) * pt,
            self.prev_y + (self.y - self.prev_y) * pt,
            self.prev_z + (self.z - self.prev_z) * pt,
        ]
    }

    /// Render-interpolated position as a `glam::DVec3`.
    #[inline]
    pub fn interpolated_pos_dvec3(&self, partial_ticks: f32) -> DVec3 {
        DVec3::from_array(self.interpolated_pos(partial_ticks))
    }

    /// Shortest-arc render-interpolated yaw in degrees (`RendererLivingEntity.interpolateRotation`).
    #[inline]
    pub fn interpolated_yaw(&self, partial_ticks: f32) -> f32 {
        interpolate_angle(self.prev_yaw, self.yaw, partial_ticks)
    }

    /// Render-interpolated pitch in degrees (`prevRotationPitch + (rotationPitch - prevRotationPitch) * pt`).
    #[inline]
    pub fn interpolated_pitch(&self, partial_ticks: f32) -> f32 {
        self.prev_pitch + (self.pitch - self.prev_pitch) * partial_ticks
    }

    /// Shortest-arc render-interpolated head yaw in degrees (`RendererLivingEntity.interpolateRotation`).
    #[inline]
    pub fn interpolated_head_yaw(&self, partial_ticks: f32) -> f32 {
        interpolate_angle(self.prev_head_yaw, self.head_yaw, partial_ticks)
    }

    /// Shortest-arc render-interpolated body yaw in degrees (`renderYawOffset`).
    #[inline]
    pub fn interpolated_render_yaw_offset(&self, partial_ticks: f32) -> f32 {
        interpolate_angle(
            self.prev_render_yaw_offset,
            self.render_yaw_offset,
            partial_ticks,
        )
    }

    /// Render-interpolated limb swing amplitude clamped to `<= 1.0`, matching
    /// `RendererLivingEntity.doRender`.
    #[inline]
    pub fn interpolated_limb_swing_amount(&self, partial_ticks: f32) -> f32 {
        let amount = self.prev_limb_swing_amount
            + (self.limb_swing_amount - self.prev_limb_swing_amount) * partial_ticks;
        amount.min(1.0)
    }

    /// Render-interpolated limb swing phase, matching `RendererLivingEntity.doRender`
    /// (`limbSwing - limbSwingAmount * (1.0F - partialTicks)`).
    #[inline]
    pub fn interpolated_limb_swing(&self, partial_ticks: f32) -> f32 {
        self.limb_swing - self.limb_swing_amount * (1.0 - partial_ticks)
    }

    /// Render-interpolated limb swing phase with vanilla 1.8.9 child 3x stride multiplier
    /// (`RendererLivingEntity.doRender`: `if (entity.isChild()) f6 *= 3.0F;`).
    #[inline]
    pub fn interpolated_limb_swing_for_age(&self, partial_ticks: f32, is_child: bool) -> f32 {
        let phase = self.interpolated_limb_swing(partial_ticks);
        if is_child { phase * 3.0 } else { phase }
    }

    /// Render-interpolated arm swing progress in `[0.0, 1.0]`, matching
    /// `EntityLivingBase.getSwingProgress(float partialTicks)`.
    #[inline]
    pub fn interpolated_swing_progress(&self, partial_ticks: f32) -> f32 {
        let mut delta = self.swing_progress - self.prev_swing_progress;
        if delta < 0.0 {
            delta += 1.0;
        }
        self.prev_swing_progress + delta * partial_ticks
    }

    /// Update the entity's hitbox `(width, height)` directly (`Entity.setSize`).
    #[inline]
    pub fn set_size(&mut self, width: f32, height: f32) {
        self.width = width;
        self.height = height;
    }

    /// Apply vanilla 1.8.9 baby `0.5x` scaling (or restore adult `1.0x` dimensions).
    #[inline]
    pub fn apply_baby_scale(&mut self, is_baby: bool) {
        let (w, h) = scaled_dimensions(&self.kind, is_baby, None);
        self.width = w;
        self.height = h;
    }

    /// Apply vanilla 1.8.9 Slime / MagmaCube `0.51000005 * size` hitbox dimensions.
    #[inline]
    pub fn apply_slime_size(&mut self, size: u8) {
        let (w, h) = slime_dimensions(size);
        self.width = w;
        self.height = h;
    }

    /// Current tick position as a `glam::DVec3`.
    #[inline]
    pub fn pos_dvec3(&self) -> DVec3 {
        DVec3::new(self.x, self.y, self.z)
    }

    /// Vanilla `Entity.getCollisionBorderSize()`:
    /// - `1.0F` for `EntityLargeFireball` (object 63, `EntityFireball.java:L245`)
    /// - `0.0F` for `EntityItemFrame` (object 71, `EntityItemFrame.java:L37`)
    /// - `0.1F` (`COLLISION_BORDER_SIZE`) for all other entities (`Entity.java`).
    #[inline]
    pub fn collision_border_size(&self) -> f32 {
        match self.kind {
            EntityKind::Object(63) => FIREBALL_COLLISION_BORDER_SIZE,
            EntityKind::Object(71) => ITEM_FRAME_COLLISION_BORDER_SIZE,
            _ => COLLISION_BORDER_SIZE,
        }
    }

    /// Painting motive title (`S10PacketSpawnPainting`), or `None` for non-paintings.
    #[inline]
    pub fn painting_title(&self) -> Option<&str> {
        self.painting_title.as_deref()
    }

    /// Painting horizontal facing direction `0..=3` (`0`=South, `1`=West, `2`=North, `3`=East).
    #[inline]
    pub fn painting_direction(&self) -> u8 {
        self.painting_direction
    }

    /// Return `(motive_title, horizontal_direction_0_to_3)` if this entity is a painting.
    #[inline]
    pub fn painting_motive_and_direction(&self) -> Option<(&str, u8)> {
        self.painting_title
            .as_deref()
            .map(|title| (title, self.painting_direction))
    }

    /// Return vanilla 1.8.9 default `(width, height)` in blocks for an `S0EPacketSpawnObject` type ID.
    #[inline]
    pub const fn object_dimensions(obj_type: u8) -> (f32, f32) {
        object_dimensions(obj_type)
    }

    /// Decode `(block_id, meta)` from `object_data` for `EntityFallingBlock` (`Object(70)`),
    /// matching `NetHandlerPlayClient.handleSpawnObject`: `Block.getStateById(data & 65535)`.
    #[inline]
    pub const fn falling_block_id_and_meta(&self) -> Option<(u16, u8)> {
        if matches!(self.kind, EntityKind::Object(70)) {
            let state_id = (self.object_data as u32) & 0xFFFF;
            Some(((state_id & 0x0FFF) as u16, ((state_id >> 12) & 0x0F) as u8))
        } else {
            None
        }
    }

    /// Decode horizontal facing `0..=3` from `object_data` for `EntityItemFrame` (`Object(71)`),
    /// matching `EnumFacing.getHorizontal(data)`.
    #[inline]
    pub const fn item_frame_facing(&self) -> Option<u8> {
        if matches!(self.kind, EntityKind::Object(71)) {
            Some((self.object_data & 0x03) as u8)
        } else {
            None
        }
    }

    /// Decode potion item metadata/damage value from `object_data` for `EntityPotion` (`Object(73)`).
    #[inline]
    pub const fn potion_damage(&self) -> Option<i16> {
        if matches!(self.kind, EntityKind::Object(73)) {
            Some(self.object_data as i16)
        } else {
            None
        }
    }

    /// Decode angler/owner entity ID from `object_data` for `EntityFishHook` (`Object(90)`).
    #[inline]
    pub const fn fish_hook_owner_id(&self) -> Option<i32> {
        if matches!(self.kind, EntityKind::Object(90)) && self.object_data > 0 {
            Some(self.object_data)
        } else {
            None
        }
    }

    /// Decode shooter entity ID from `object_data` for `EntityArrow` (`Object(60)`).
    #[inline]
    pub const fn arrow_shooter_id(&self) -> Option<i32> {
        if matches!(self.kind, EntityKind::Object(60)) && self.object_data > 0 {
            Some(self.object_data)
        } else {
            None
        }
    }

    /// Decode `EnumMinecartType` network ID (`0..=6`) from `object_data` for `EntityMinecart` (`Object(10)`).
    #[inline]
    pub const fn minecart_type(&self) -> Option<u8> {
        if matches!(self.kind, EntityKind::Object(10)) {
            Some(self.object_data as u8)
        } else {
            None
        }
    }

    /// Apply vanilla 1.8.9 `Entity.setVelocity(double, double, double)`.
    ///
    /// Matches `EntityEnderEye.setVelocity`, `EntityThrowable.setVelocity`, `EntityArrow.setVelocity`,
    /// `EntityFireworkRocket.setVelocity` (initializing yaw/pitch from velocity when both `prev_yaw`
    /// and `prev_pitch` are `0.0`), and `EntityFishHook.setVelocity` (caching `client_v*`).
    pub fn set_velocity(&mut self, vx: f64, vy: f64, vz: f64) {
        self.vx = vx;
        self.vy = vy;
        self.vz = vz;
        if matches!(self.kind, EntityKind::Object(90)) {
            self.client_vx = vx;
            self.client_vy = vy;
            self.client_vz = vz;
        }
        if matches!(
            self.kind,
            EntityKind::Object(60 | 61 | 62 | 65 | 72 | 73 | 75 | 76)
        ) && self.prev_pitch == 0.0
            && self.prev_yaw == 0.0
            && (vx != 0.0 || vy != 0.0 || vz != 0.0)
        {
            let horiz = (vx * vx + vz * vz).sqrt();
            let yaw = (vx.atan2(vz) * 180.0 / 3.1415927410125732) as f32;
            let pitch = (vy.atan2(horiz) * 180.0 / 3.1415927410125732) as f32;
            self.prev_yaw = yaw;
            self.yaw = yaw;
            self.prev_pitch = pitch;
            self.pitch = pitch;
        }
    }

    /// Apply vanilla 1.8.9 `EntityFireball(World, x, y, z, accelX, accelY, accelZ)` acceleration
    /// normalization (`accel = (ax, ay, az) / sqrt(ax^2 + ay^2 + az^2) * 0.1`).
    pub fn set_fireball_acceleration(&mut self, ax: f64, ay: f64, az: f64) {
        let len = (ax * ax + ay * ay + az * az).sqrt();
        if len > 0.0 {
            self.accel_x = ax / len * 0.1;
            self.accel_y = ay / len * 0.1;
            self.accel_z = az / len * 0.1;
        } else {
            self.accel_x = 0.0;
            self.accel_y = 0.0;
            self.accel_z = 0.0;
        }
    }

    /// Smoothly orient projectile `yaw`/`pitch` along `(vx, vy, vz)` matching vanilla 1.8.9
    /// `EntityEnderEye.onUpdate`, `EntityThrowable.onUpdate`, `EntityArrow.onUpdate`,
    /// `EntityFireworkRocket.onUpdate`, and `EntityFishHook.onUpdate`.
    fn align_projectile_rotation_to_velocity(&mut self) {
        if self.vx == 0.0 && self.vy == 0.0 && self.vz == 0.0 {
            return;
        }
        let horiz = (self.vx * self.vx + self.vz * self.vz).sqrt();
        self.yaw = (self.vx.atan2(self.vz) * 180.0 / 3.1415927410125732) as f32;
        self.pitch = (self.vy.atan2(horiz) * 180.0 / 3.1415927410125732) as f32;
        while self.pitch - self.prev_pitch < -180.0 {
            self.prev_pitch -= 360.0;
        }
        while self.pitch - self.prev_pitch >= 180.0 {
            self.prev_pitch += 360.0;
        }
        while self.yaw - self.prev_yaw < -180.0 {
            self.prev_yaw -= 360.0;
        }
        while self.yaw - self.prev_yaw >= 180.0 {
            self.prev_yaw += 360.0;
        }
        self.pitch = self.prev_pitch + (self.pitch - self.prev_pitch) * 0.2;
        self.yaw = self.prev_yaw + (self.yaw - self.prev_yaw) * 0.2;
    }

    /// The cursor needs a dragon as the owner of its seven parts even
    /// though the parent itself cannot collide.
    #[inline]
    pub fn is_raycast_candidate(&self) -> bool {
        self.can_be_collided_with() || self.dragon_part_boxes().is_some()
    }

    pub fn dragon_part_boxes(&self) -> Option<&[Aabb; crate::dragon::PART_COUNT]> {
        if self.is_dead || self.is_spectator {
            return None;
        }
        self.dragon.as_ref().map(|dragon| &dragon.boxes)
    }

    /// Matches vanilla 1.8.9 `Entity.canBeCollidedWith()` + `EntitySelectors.NOT_SPECTATING`
    /// used by `EntityRenderer.getMouseOver`.
    #[inline]
    pub fn can_be_collided_with(&self) -> bool {
        if self.is_dead || self.is_spectator {
            return false;
        }
        match self.kind {
            // EntityDragon.canBeCollidedWith() returns false in 1.8.9 (EntityDragon.java:579-581);
            // dragon damage goes through its EntityDragonPart sub-hitboxes.
            EntityKind::Mob(63) => false,
            EntityKind::Player { .. } | EntityKind::Mob(_) => true,
            EntityKind::Object(obj_type) => {
                // Marker ArmorStands (width == 0 && height == 0) return false in EntityArmorStand.canBeCollidedWith().
                if obj_type == 78 && self.width == 0.0 && self.height == 0.0 {
                    return false;
                }
                // Boat(1), Minecart(10), PrimedTNT(50), EnderCrystal(51), LargeFireball(63),
                // FallingBlock(70), ItemFrame(71), LeashKnot(77), ArmorStand(78).
                // SmallFireball(64) and WitherSkull(66) override canBeCollidedWith() -> false in 1.8.9.
                matches!(obj_type, 1 | 10 | 50 | 51 | 63 | 70 | 71 | 77 | 78)
            }
            EntityKind::Painting { .. } => true,
            EntityKind::Item | EntityKind::XpOrb | EntityKind::Lightning => false,
        }
    }

    /// Returns `true` if this entity overrides `Entity.setPositionAndRotation2` with multi-tick
    /// client interpolation (`EntityLivingBase`, `EntityBoat`, `EntityMinecart`, `EntityFishHook`).
    /// Non-living projectiles (`EntityEnderEye(72)`, arrows, snowballs, pearls, potions, items, TNT)
    /// inherit `Entity.setPositionAndRotation2` which snaps immediately (`interp_steps = 0`) so
    /// client-side `pos += v` runs every tick without stalling!
    #[inline]
    pub fn uses_vanilla_interp(&self) -> bool {
        matches!(
            self.kind,
            EntityKind::Player { .. }
                | EntityKind::Mob(_)
                | EntityKind::Object(1 | 10 | 78 | 90)
        )
    }

    /// Schedule vanilla client interpolation (`Entity.setPositionAndRotation2`).
    ///
    /// - `Player` / `Mob` / `ArmorStand(78)` / `FishHook(90)`: interpolates over `steps` (`3`).
    /// - `Minecart(10)`: interpolates over `steps + 2` (`5`).
    /// - `Boat(1)`: interpolates over `steps + 5` (`8`).
    /// - All other non-living entities (including `EntityEnderEye(72)`, arrows, throwables,
    ///   items, TNT, falling blocks): snaps immediately (`interp_steps = 0`) while keeping
    ///   `prev_x/y/z` intact for smooth sub-tick rendering and continuous `pos += v` integration!
    #[inline]
    pub fn set_interp_target(
        &mut self,
        x: f64,
        y: f64,
        z: f64,
        yaw: f32,
        pitch: f32,
        steps: u8,
    ) {
        self.set_interp_target_ex(x, y, z, yaw, pitch, steps, false);
    }

    /// Schedule vanilla client interpolation (`Entity.setPositionAndRotation2(x, y, z, yaw, pitch, steps, isTeleport)`).
    #[inline]
    #[allow(clippy::too_many_arguments)]
    pub fn set_interp_target_ex(
        &mut self,
        x: f64,
        y: f64,
        z: f64,
        yaw: f32,
        pitch: f32,
        steps: u8,
        is_teleport: bool,
    ) {
        let yaw = if yaw.is_finite() { yaw } else { self.yaw };
        let pitch = if pitch.is_finite() { pitch } else { self.pitch };

        if matches!(self.kind, EntityKind::Object(1)) {
            // Exact `EntityBoat.setPositionAndRotation2` (`EntityBoat.java:128-164`):
            // 1. Teleport (`S18`) while ridden snaps immediately and zeroes velocity.
            // 2. Empty OR remotely-ridden (`!is_locally_ridden`) uses `steps + 5` (8 ticks).
            // 3. Locally-ridden (`is_locally_ridden`) ignores non-teleport updates within `dist_sq <= 1.0`, else 3 steps.
            if is_teleport && self.is_ridden {
                self.prev_x = x;
                self.prev_y = y;
                self.prev_z = z;
                self.x = x;
                self.y = y;
                self.z = z;
                self.yaw = yaw;
                self.pitch = pitch;
                self.target_x = x;
                self.target_y = y;
                self.target_z = z;
                self.target_yaw = yaw;
                self.target_pitch = pitch;
                self.vx = 0.0;
                self.vy = 0.0;
                self.vz = 0.0;
                self.interp_steps = 0;
                return;
            }
            if self.is_locally_ridden {
                let dx = x - self.x;
                let dy = y - self.y;
                let dz = z - self.z;
                if dx * dx + dy * dy + dz * dz <= 1.0 {
                    return;
                }
                self.interp_steps = 3;
            } else {
                self.interp_steps = steps.saturating_add(5);
            }
            self.target_x = x;
            self.target_y = y;
            self.target_z = z;
            self.target_yaw = yaw;
            self.target_pitch = pitch;
            return;
        }

        self.target_x = x;
        self.target_y = y;
        self.target_z = z;
        self.target_yaw = yaw;
        self.target_pitch = pitch;
        match self.kind {
            EntityKind::Player { .. }
            | EntityKind::Mob(_)
            | EntityKind::Object(78) => {
                self.interp_steps = steps;
            }
            EntityKind::Object(90) => {
                self.interp_steps = steps;
                self.vx = self.client_vx;
                self.vy = self.client_vy;
                self.vz = self.client_vz;
            }
            EntityKind::Object(10) => {
                self.interp_steps = steps.saturating_add(2);
            }
            _ => {
                self.x = x;
                self.y = y;
                self.z = z;
                self.yaw = yaw;
                self.pitch = pitch;
                self.interp_steps = 0;
            }
        }
    }

    /// Schedule smooth shortest-arc head yaw interpolation (`S19PacketEntityHeadLook`) so mob and
    /// remote player heads turn smoothly across render frames instead of snapping on packet arrival.
    #[inline]
    pub fn set_head_yaw_target(&mut self, head_yaw: f32, steps: u8) {
        if !head_yaw.is_finite() {
            return;
        }
        self.target_head_yaw = head_yaw;
        if self.uses_vanilla_interp() && steps > 0 {
            self.head_yaw_interp_steps = steps;
        } else {
            self.head_yaw = head_yaw;
            self.head_yaw_interp_steps = 0;
        }
    }

    /// Apply vanilla 1.8.9 `DataWatcher` index 0 entity status bitmask (`S1CPacketEntityMetadata`).
    #[inline]
    pub fn apply_entity_flags(&mut self, flags: u8) {
        self.burning = (flags & 0x01) != 0;
        self.sneaking = (flags & 0x02) != 0;
        self.sprinting = (flags & 0x08) != 0;
        self.using_item = (flags & 0x10) != 0;
        self.invisible = (flags & 0x20) != 0;
    }

    /// Trigger vanilla 10-tick damage hurt flash ONLY without limb flinch
    /// (`EntityLivingBase.performHurtAnimation`, triggered by `S0BPacketAnimation` type `1`).
    #[inline]
    pub fn perform_hurt_animation(&mut self) {
        self.hurt_time = 10;
    }

    /// Trigger vanilla 10-tick damage hurt flash and limb flinch (`EntityLivingBase.handleStatusUpdate(2)`).
    #[inline]
    pub fn trigger_hurt(&mut self) {
        self.hurt_time = 10;
        self.limb_swing_amount = 1.5;
    }

    /// Start a vanilla 6-tick arm swing animation (`EntityLivingBase.swingItem`, `S0BPacketAnimation` type 0).
    ///
    /// Matches `EntityLivingBase.java:949-957`: sets `swing_progress_int = -1` and `is_swinging = true`
    /// when idle or past the midpoint (`>= 3`), producing a smooth 0-tick ramp (`0/6 -> 1/6 -> ... -> 5/6 -> 0.0`).
    #[inline]
    pub fn trigger_swing(&mut self) {
        if !self.is_swinging || self.swing_progress_int >= 3 || self.swing_progress_int < 0 {
            self.swing_progress_int = -1;
            self.is_swinging = true;
        }
    }

    /// Apply Squid water-velocity-driven yaw (`EntitySquid.onLivingUpdate`, `EntitySquid.java:136-138`).
    #[inline]
    pub fn apply_squid_yaw(&mut self, render_yaw_offset: f32) {
        self.render_yaw_offset = render_yaw_offset;
        self.yaw = render_yaw_offset;
    }

    /// Apply vanilla 1.8.9 `EntityBat.onUpdate()` (`EntityBat.java:86-94`) client-side
    /// ceiling-hanging snap or mid-air vertical motion damping.
    #[inline]
    pub fn tick_bat_client(&mut self, is_hanging: bool) {
        if is_hanging {
            self.vx = 0.0;
            self.vy = 0.0;
            self.vz = 0.0;
            self.y = self.y.floor() + 1.0 - self.height as f64;
            self.target_y = self.y;
        } else {
            self.vy *= 0.6000000238418579;
        }
    }

    /// Lock Guardian entity yaw to `head_yaw` while tracking a beam target (`EntityGuardian.java:333-335`).
    #[inline]
    pub fn apply_guardian_target_yaw_lock(&mut self) {
        self.yaw = self.head_yaw;
    }

    /// Synchronize a saddled ridden Horse's yaw, pitch, body yaw, and head yaw to its rider
    /// (`EntityHorse.moveEntityWithHeading`, `EntityHorse.java:1013-1017`).
    #[inline]
    pub fn sync_ridden_horse_yaw(&mut self, rider_yaw: f32, rider_pitch: f32) {
        let yaw = rider_yaw % 360.0;
        let pitch = (rider_pitch * 0.5) % 360.0;
        self.prev_yaw = yaw;
        self.yaw = yaw;
        self.pitch = pitch;
        self.render_yaw_offset = yaw;
        self.head_yaw = yaw;
    }

    /// Synchronize a mounted rider's body yaw (`render_yaw_offset`) to its vehicle's body yaw
    /// (`EntityChicken`/`EntityHorse`/`EntitySkeleton` `updateRidden` / `updateRiderPosition`).
    #[inline]
    pub fn sync_rider_body_yaw(&mut self, vehicle_render_yaw: f32) {
        self.render_yaw_offset = vehicle_render_yaw;
    }

    /// Advance one 20 Hz client tick matching vanilla 1.8.9 `EntityLivingBase.onUpdate` /
    /// `EntityOtherPlayerMP.onUpdate`:
    /// 1. Snapshot previous position, rotation, body yaw, and swing progress.
    /// 2. Step 3-tick vanilla client position/rotation interpolation.
    /// 3. Advance hurt and arm swing timers.
    /// 4. Smooth limb swing amplitude (`f1 = min(sqrt(dx^2 + dz^2) * 4.0, 1.0); limb_swing_amount += (f1 - limb_swing_amount) * 0.4; limb_swing += limb_swing_amount`).
    /// 5. Track body yaw (`render_yaw_offset`) and normalize previous-tick angles to stay within `[-180, 180)`.
    pub fn tick(&mut self) {
        // Locally piloted boats (`EntityBoat.isBoatEmpty == false`, `EntityBoat.java:247-346`) are
        // stepped directly by `GameSession` via `BoatPhysicsState::tick()` every 20Hz tick; avoid
        // overwriting `prev_{x,y,z,yaw,pitch}` or running empty-boat interpolation over them!
        if self.is_locally_ridden && matches!(self.kind, EntityKind::Object(1)) {
            self.age_ticks = self.age_ticks.saturating_add(1);
            if self.hurt_time > 0 {
                self.hurt_time -= 1;
            }
            return;
        }

        self.prev_swing_progress = self.swing_progress;
        self.prev_x = self.x;
        self.prev_y = self.y;
        self.prev_z = self.z;
        self.prev_yaw = self.yaw;
        self.prev_pitch = self.pitch;
        self.prev_head_yaw = self.head_yaw;
        self.prev_render_yaw_offset = self.render_yaw_offset;

        if self.dragon.is_some() {
            self.yaw = wrap_angle_delta_f32(self.yaw);
        }
        self.age_ticks = self.age_ticks.saturating_add(1);

        if self.hurt_time > 0 {
            self.hurt_time -= 1;
        }

        if self.is_riding {
            // Exact vanilla `World.java:1310-1314` / `Entity.updateRidden()` / `EntityLivingBase.updateRidden()`:
            // While mounted, skip client position/rotation interpolation and velocity integration
            // (position and body yaw are driven by the vehicle's `updateRiderPosition`).
            self.vx = 0.0;
            self.vy = 0.0;
            self.vz = 0.0;
        } else {
            if self.interp_steps > 0 && !self.dragon.as_ref().is_some_and(|d| d.no_ai) {
                let steps = self.interp_steps as f64;
                self.x += (self.target_x - self.x) / steps;
                self.y += (self.target_y - self.y) / steps;
                self.z += (self.target_z - self.z) / steps;

                let d_yaw = wrap_angle_delta_f64((self.target_yaw as f64) - (self.yaw as f64));
                // Match `Entity.setRotation` (`Entity.java:222-225`): wrap yaw/pitch modulo 360.0.
                self.yaw = (((self.yaw as f64) + d_yaw / steps) as f32) % 360.0;
                self.pitch = (((self.pitch as f64)
                    + ((self.target_pitch as f64) - (self.pitch as f64)) / steps)
                    as f32)
                    % 360.0;

                self.interp_steps -= 1;
            } else {
                let has_vel = self.vx != 0.0 || self.vy != 0.0 || self.vz != 0.0;
                let has_accel =
                    self.accel_x != 0.0 || self.accel_y != 0.0 || self.accel_z != 0.0;
                // Exact vanilla 1.8.9 client-side motion integration between server position packets.
                match self.kind {
                    // EntityEnderEye (72): pure velocity integration, zero gravity, zero drag, ignores ground
                    // (`EntityEnderEye.onUpdate`: pos += motion; smooth yaw/pitch alignment).
                    EntityKind::Object(72) if has_vel => {
                        self.x += self.vx;
                        self.y += self.vy;
                        self.z += self.vz;
                        self.align_projectile_rotation_to_velocity();
                    }
                    // EntityArrow (60): `EntityArrow.onUpdate` -> skip motion when `in_ground` (raytraced in session)
                    EntityKind::Object(60) if !self.on_ground && !self.in_ground => {
                        self.x += self.vx;
                        self.y += self.vy;
                        self.z += self.vz;
                        self.align_projectile_rotation_to_velocity();
                        self.vx *= 0.99;
                        self.vy *= 0.99;
                        self.vz *= 0.99;
                        self.vy -= 0.05;
                    }
                    // EntitySnowball (61), EntityEgg (62), EntityEnderPearl (65):
                    // `EntityThrowable.onUpdate` -> pos += v; drag 0.99F; gravity -0.03F
                    EntityKind::Object(61 | 62 | 65) if !self.on_ground => {
                        self.x += self.vx;
                        self.y += self.vy;
                        self.z += self.vz;
                        self.align_projectile_rotation_to_velocity();
                        self.vx *= 0.99;
                        self.vy *= 0.99;
                        self.vz *= 0.99;
                        self.vy -= 0.03;
                    }
                    // EntityPotion (73): `EntityPotion.getGravityVelocity()` = 0.05F, drag 0.99F
                    EntityKind::Object(73) if !self.on_ground => {
                        self.x += self.vx;
                        self.y += self.vy;
                        self.z += self.vz;
                        self.align_projectile_rotation_to_velocity();
                        self.vx *= 0.99;
                        self.vy *= 0.99;
                        self.vz *= 0.99;
                        self.vy -= 0.05;
                    }
                    // EntityExpBottle (75): `EntityExpBottle.getGravityVelocity()` = 0.07F, drag 0.99F
                    EntityKind::Object(75) if !self.on_ground => {
                        self.x += self.vx;
                        self.y += self.vy;
                        self.z += self.vz;
                        self.align_projectile_rotation_to_velocity();
                        self.vx *= 0.99;
                        self.vy *= 0.99;
                        self.vz *= 0.99;
                        self.vy -= 0.07;
                    }
                    // EntityFireworkRocket (76): `EntityFireworkRocket.onUpdate`
                    // -> vx *= 1.15; vz *= 1.15; vy += 0.04; pos += v;
                    EntityKind::Object(76) if !self.on_ground => {
                        self.vx *= 1.15;
                        self.vz *= 1.15;
                        self.vy += 0.04;
                        self.x += self.vx;
                        self.y += self.vy;
                        self.z += self.vz;
                        self.align_projectile_rotation_to_velocity();
                    }
                    // EntityFishHook (90): `EntityFishHook.onUpdate` (in air)
                    // -> pos += v; vy -= 0.03999999910593033; v *= 0.92F
                    EntityKind::Object(90) if !self.on_ground => {
                        self.x += self.vx;
                        self.y += self.vy;
                        self.z += self.vz;
                        self.align_projectile_rotation_to_velocity();
                        self.vy -= 0.03999999910593033;
                        self.vx *= 0.92;
                        self.vy *= 0.92;
                        self.vz *= 0.92;
                    }
                    // EntityLargeFireball (63), EntitySmallFireball (64), EntityWitherSkull (66):
                    // `EntityFireball.onUpdate` -> pos += v; smooth rotation along velocity; v += accel; v *= factor.
                    EntityKind::Object(63 | 64 | 66) if !self.on_ground && (has_vel || has_accel) => {
                        self.x += self.vx;
                        self.y += self.vy;
                        self.z += self.vz;
                        let horiz = (self.vx * self.vx + self.vz * self.vz).sqrt();
                        if horiz > 1e-6 || self.vy.abs() > 1e-6 {
                            let target_yaw = (self.vz.atan2(self.vx) * 180.0 / std::f64::consts::PI) as f32 + 90.0;
                            let target_pitch = (horiz.atan2(self.vy) * 180.0 / std::f64::consts::PI) as f32 - 90.0;
                            let dyaw = wrap_angle_delta_f32(target_yaw - self.prev_yaw);
                            let dpitch = wrap_angle_delta_f32(target_pitch - self.prev_pitch);
                            self.yaw = self.prev_yaw + dyaw * 0.2;
                            self.pitch = self.prev_pitch + dpitch * 0.2;
                        }
                        self.vx += self.accel_x;
                        self.vy += self.accel_y;
                        self.vz += self.accel_z;
                        let factor = if matches!(self.kind, EntityKind::Object(66))
                            && self.wither_skull_invulnerable
                        {
                            0.73
                        } else {
                            0.95
                        };
                        self.vx *= factor;
                        self.vy *= factor;
                        self.vz *= factor;
                    }
                    // EntityBoat (1) when `!is_locally_ridden` and `interp_steps == 0` (`EntityBoat.java:221-246`):
                    EntityKind::Object(1) if !self.is_locally_ridden && has_vel => {
                        self.x += self.vx;
                        self.y += self.vy;
                        self.z += self.vz;
                        self.vx *= 0.99;
                        self.vy *= 0.95;
                        self.vz *= 0.99;
                    }
                    // EntityTNTPrimed (50) & EntityFallingBlock (70):
                    // `onUpdate` -> vy -= 0.03999999910593033; pos += v; v *= 0.9800000190734863
                    EntityKind::Object(50 | 70) if !self.on_ground => {
                        self.vy -= 0.03999999910593033;
                        self.x += self.vx;
                        self.y += self.vy;
                        self.z += self.vz;
                        self.vx *= 0.9800000190734863;
                        self.vy *= 0.9800000190734863;
                        self.vz *= 0.9800000190734863;
                    }
                    // EntityItem (2): `EntityItem.onUpdate`
                    // -> vy -= 0.03999999910593033; pos += v; vx *= 0.98F; vy *= 0.9800000190734863; vz *= 0.98F
                    EntityKind::Item | EntityKind::Object(2) if !self.on_ground => {
                        self.vy -= 0.03999999910593033;
                        self.x += self.vx;
                        self.y += self.vy;
                        self.z += self.vz;
                        self.vx *= 0.98;
                        self.vy *= 0.9800000190734863;
                        self.vz *= 0.98;
                    }
                    // EntityLightningBolt (`EntityLightningBolt.java:91-125`):
                    // ticks down `lightning_state` from 2; re-flashes `1..=3` times; then expires (`setDead`).
                    EntityKind::Lightning => {
                        self.lightning_state = self.lightning_state.saturating_sub(1);
                        if self.lightning_state < 0 && self.bolt_living_time > 0 {
                            self.bolt_vertex = self
                                .bolt_vertex
                                .wrapping_mul(6_364_136_223_846_793_005)
                                .wrapping_add(1_442_695_040_888_963_407);
                            let threshold = -(((self.bolt_vertex >> 33) % 10) as i8);
                            if self.lightning_state < threshold {
                                self.bolt_living_time -= 1;
                                self.lightning_state = 1;
                            }
                        }
                        if self.age_ticks >= 40 {
                            self.bolt_living_time = 0;
                            self.lightning_state = -1;
                        }
                    }
                    // EntityLivingBase client-side motion decay (`onLivingUpdate`, `!isServerWorld()`).
                    EntityKind::Player { .. } | EntityKind::Mob(_) | EntityKind::Object(78)
                        if has_vel =>
                    {
                        self.vx *= 0.98;
                        self.vy *= 0.98;
                        self.vz *= 0.98;
                    }
                    _ => {}
                }
            }

            // Exact vanilla `EntityLivingBase.onLivingUpdate()` (`EntityLivingBase.java:1422-1432`):
            // zero sub-threshold living velocity EVERY tick unconditionally, even during `interp_steps > 0`.
            if matches!(
                self.kind,
                EntityKind::Player { .. } | EntityKind::Mob(_) | EntityKind::Object(78)
            ) {
                if self.vx.abs() < 0.005 {
                    self.vx = 0.0;
                }
                if self.vy.abs() < 0.005 {
                    self.vy = 0.0;
                }
                if self.vz.abs() < 0.005 {
                    self.vz = 0.0;
                }
            }
        }

        if let Some(dragon) = self.dragon.as_mut() {
            dragon.tick(self.prev_yaw, self.prev_y, [self.x, self.y, self.z], self.yaw);
        }
        if self.arrow_shake > 0 {
            self.arrow_shake -= 1;
        }
        if self.head_yaw_interp_steps > 0 {
            let steps = self.head_yaw_interp_steps as f64;
            let d_head =
                wrap_angle_delta_f64((self.target_head_yaw as f64) - (self.head_yaw as f64));
            self.head_yaw = ((self.head_yaw as f64) + d_head / steps) as f32;
            self.head_yaw_interp_steps -= 1;
        }

        // Exact vanilla `EntityLivingBase.updateArmSwingProgress()` (`EntityLivingBase.java:990-1003`).
        const ARM_SWING_END: i8 = 6;
        if self.is_swinging {
            self.swing_progress_int += 1;
            if self.swing_progress_int >= ARM_SWING_END {
                self.swing_progress_int = 0;
                self.is_swinging = false;
            }
        } else {
            self.swing_progress_int = 0;
        }
        self.swing_progress = (self.swing_progress_int as f32) / ARM_SWING_DURATION;

        // Vanilla 1.8.9 EntityLivingBase.moveEntityWithHeading / EntityOtherPlayerMP.onUpdate:
        // While riding, moveEntityWithHeading does not run so limbSwingAmount decays to 0.
        self.prev_limb_swing_amount = self.limb_swing_amount;
        let dx = self.x - self.prev_x;
        let dz = self.z - self.prev_z;
        let mut f1 = if self.is_riding {
            0.0
        } else {
            ((dx * dx + dz * dz).sqrt() as f32) * 4.0
        };
        if f1 > 1.0 {
            f1 = 1.0;
        }
        self.limb_swing_amount += (f1 - self.limb_swing_amount) * 0.4;
        self.limb_swing += self.limb_swing_amount;

        // Vanilla 1.8.9 body yaw tracking (skipped while riding so `sync_rider_body_yaw` owns body yaw):
        // - Ender Dragon (63), Silverfish (60), Endermite (67): lock `renderYawOffset = rotationYaw`.
        // - Squid (94): driven by `EntitySquid.onLivingUpdate` (`tick_squid_client` + `apply_squid_yaw`).
        // - Other mobs (`EntityLiving`): `EntityBodyHelper.updateRenderAngles()`.
        // - Players (`EntityLivingBase`): standard `updateDistance` body yaw tracking.
        if !self.is_riding {
            match self.kind {
                EntityKind::Mob(60 | 63 | 67) => {
                    self.render_yaw_offset = self.yaw;
                }
                EntityKind::Mob(94) => {}
                EntityKind::Mob(_) => {
                    // Exact vanilla `EntityBodyHelper.updateRenderAngles()` (`EntityBodyHelper.java:14-44`):
                    // While moving, align body to `self.yaw` and clamp `self.head_yaw` to within `±75°` of body;
                    // while stationary, pull body toward `self.head_yaw` (`±75°` decaying to `0°` over ticks 10..20).
                    let dist_sq_f64 = dx * dx + dz * dz;
                    if dist_sq_f64 > 2.500000277905201e-7 {
                        self.render_yaw_offset = self.yaw;
                        let diff = wrap_angle_delta_f32(self.render_yaw_offset - self.head_yaw)
                            .clamp(-75.0, 75.0);
                        self.head_yaw = self.render_yaw_offset - diff;
                        self.prev_render_head_yaw = self.head_yaw;
                        self.body_rotation_tick_counter = 0;
                    } else {
                        let mut max_diff = 75.0_f32;
                        if wrap_angle_delta_f32(self.head_yaw - self.prev_render_head_yaw).abs() > 15.0 {
                            self.body_rotation_tick_counter = 0;
                            self.prev_render_head_yaw = self.head_yaw;
                        } else {
                            self.body_rotation_tick_counter =
                                self.body_rotation_tick_counter.saturating_add(1);
                            if self.body_rotation_tick_counter > 10 {
                                max_diff = ((1.0
                                    - (self.body_rotation_tick_counter - 10) as f32 / 10.0)
                                    * 75.0)
                                    .max(0.0);
                            }
                        }
                        let diff = wrap_angle_delta_f32(self.head_yaw - self.render_yaw_offset)
                            .clamp(-max_diff, max_diff);
                        self.render_yaw_offset = self.head_yaw - diff;
                    }
                }
                _ => {
                    let dist_sq = (dx * dx + dz * dz) as f32;
                    let mut target_body_yaw = self.render_yaw_offset;
                    if dist_sq > 0.0025000002_f32 {
                        target_body_yaw =
                            (dz.atan2(dx) as f32) * 180.0 / std::f32::consts::PI - 90.0;
                    }
                    if self.swing_progress > 0.0 {
                        target_body_yaw = self.yaw;
                    }
                    let body_delta =
                        wrap_angle_delta_f32(target_body_yaw - self.render_yaw_offset);
                    self.render_yaw_offset += body_delta * 0.3;
                    let head_body_diff =
                        wrap_angle_delta_f32(self.yaw - self.render_yaw_offset).clamp(-75.0, 75.0);
                    self.render_yaw_offset = self.yaw - head_body_diff;
                    if head_body_diff * head_body_diff > 2500.0 {
                        self.render_yaw_offset += head_body_diff * 0.2;
                    }
                }
            }
        }

        // Vanilla 1.8.9 EntityLivingBase.onUpdate range checks: keep (cur - prev) in [-180, 180).
        if self.yaw.is_finite() && self.prev_yaw.is_finite() {
            while self.yaw - self.prev_yaw < -180.0 {
                self.prev_yaw -= 360.0;
            }
            while self.yaw - self.prev_yaw >= 180.0 {
                self.prev_yaw += 360.0;
            }
        }
        if self.render_yaw_offset.is_finite() && self.prev_render_yaw_offset.is_finite() {
            while self.render_yaw_offset - self.prev_render_yaw_offset < -180.0 {
                self.prev_render_yaw_offset -= 360.0;
            }
            while self.render_yaw_offset - self.prev_render_yaw_offset >= 180.0 {
                self.prev_render_yaw_offset += 360.0;
            }
        }
        if self.pitch.is_finite() && self.prev_pitch.is_finite() {
            while self.pitch - self.prev_pitch < -180.0 {
                self.prev_pitch -= 360.0;
            }
            while self.pitch - self.prev_pitch >= 180.0 {
                self.prev_pitch += 360.0;
            }
        }
        if self.head_yaw.is_finite() && self.prev_head_yaw.is_finite() {
            while self.head_yaw - self.prev_head_yaw < -180.0 {
                self.prev_head_yaw -= 360.0;
            }
            while self.head_yaw - self.prev_head_yaw >= 180.0 {
                self.prev_head_yaw += 360.0;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_tick_vanilla_interpolation_and_partial_ticks() {
        let mut e = TrackedEntity::new(
            1,
            EntityKind::Player {
                uuid: [0u8; 16],
                name: "Steve".to_string(),
            },
            0,
            0,
            0,
            0.0,
            0.0,
            0.0,
        );

        // Schedule 3-tick interpolation to (3.0, 1.5, -6.0), yaw 90, pitch -30.
        e.set_interp_target(3.0, 1.5, -6.0, 90.0, -30.0, 3);
        assert_eq!(e.interp_steps, 3);

        // Tick 1: moves 1/3 of the way
        e.tick();
        assert_eq!(e.interp_steps, 2);
        assert!((e.prev_x - 0.0).abs() < 1e-12);
        assert!((e.x - 1.0).abs() < 1e-12);
        assert!((e.y - 0.5).abs() < 1e-12);
        assert!((e.z - -2.0).abs() < 1e-12);
        assert!((e.yaw - 30.0).abs() < 1e-5);
        assert!((e.pitch - -10.0).abs() < 1e-5);

        // Render partial_ticks interpolation between tick 0 and tick 1
        let mid = e.interpolated_pos(0.5);
        assert!((mid[0] - 0.5).abs() < 1e-12);
        assert!((mid[1] - 0.25).abs() < 1e-12);
        assert!((mid[2] - -1.0).abs() < 1e-12);

        // Tick 2: moves half of remaining 2/3 -> 2/3 total
        e.tick();
        assert_eq!(e.interp_steps, 1);
        assert!((e.x - 2.0).abs() < 1e-12);
        assert!((e.y - 1.0).abs() < 1e-12);
        assert!((e.z - -4.0).abs() < 1e-12);
        assert!((e.yaw - 60.0).abs() < 1e-5);
        assert!((e.pitch - -20.0).abs() < 1e-5);

        // Tick 3: arrives at exact target
        e.tick();
        assert_eq!(e.interp_steps, 0);
        assert!((e.x - 3.0).abs() < 1e-12);
        assert!((e.y - 1.5).abs() < 1e-12);
        assert!((e.z - -6.0).abs() < 1e-12);
        assert!((e.yaw - 90.0).abs() < 1e-5);
        assert!((e.pitch - -30.0).abs() < 1e-5);

        // Tick 4: stays at target and prev matches current
        e.tick();
        assert_eq!(e.interp_steps, 0);
        assert_eq!(e.interpolated_pos(0.0), [3.0, 1.5, -6.0]);
        assert_eq!(e.interpolated_pos(1.0), [3.0, 1.5, -6.0]);
    }

    #[test]
    fn yaw_interpolation_takes_shortest_arc_across_wraparound() {
        let mut e = TrackedEntity::new(2, EntityKind::Mob(54), 0, 0, 0, 170.0, 0.0, 170.0);
        e.set_interp_target(0.0, 0.0, 0.0, -170.0, 0.0, 3);

        // Shortest delta from +170 to -170 is +20 deg (not -340 deg).
        e.tick();
        assert!((e.yaw - (170.0 + 20.0 / 3.0)).abs() < 1e-4);
        e.tick();
        e.tick();
        assert!((e.yaw - 190.0).abs() < 1e-4);
    }

    #[test]
    fn flags_hurt_and_swing_timers() {
        let mut e = TrackedEntity::new(3, EntityKind::Mob(50), 0, 0, 0, 0.0, 0.0, 0.0);
        e.apply_entity_flags(0x01 | 0x02 | 0x08 | 0x10 | 0x20);
        assert!(e.burning && e.sneaking && e.sprinting && e.using_item && e.invisible);
        e.apply_entity_flags(0);
        assert!(!e.burning && !e.sneaking && !e.sprinting && !e.using_item && !e.invisible);

        e.trigger_hurt();
        e.trigger_swing();
        assert_eq!(e.hurt_time, 10);
        // Exact vanilla EntityLivingBase.swingItem(): sets swing_progress_int = -1, is_swinging = true,
        // and ramps smoothly from 0.0 on tick 1 -> 1/6..5/6 on ticks 2..6 -> 0.0 on tick 7.
        assert!(e.is_swinging);
        assert_eq!(e.swing_progress_int, -1);
        assert_eq!(e.swing_progress, 0.0);

        // Tick 1: swing_progress_int -> 0, swing_progress -> 0.0
        e.tick();
        assert_eq!(e.swing_progress_int, 0);
        assert_eq!(e.swing_progress, 0.0);

        // Ticks 2..=6: swing_progress_int -> 1..=5, swing_progress -> 1/6..=5/6
        for expected_int in 1..=5 {
            e.tick();
            assert_eq!(e.swing_progress_int, expected_int);
            assert!(
                (e.swing_progress - expected_int as f32 / 6.0).abs() < 1e-6,
                "tick {}: {}",
                expected_int + 1,
                e.swing_progress
            );
        }
        assert_eq!(e.hurt_time, 4);

        // Tick 7: wraps back to 0.0 with prev_swing_progress == 5/6
        e.tick();
        assert!(!e.is_swinging);
        assert_eq!(e.swing_progress_int, 0);
        assert_eq!(e.swing_progress, 0.0);
        assert!((e.prev_swing_progress - 5.0 / 6.0).abs() < 1e-5);
        assert_eq!(e.hurt_time, 3);
    }

    #[test]
    fn bounding_box_matches_vanilla_player_size() {
        let e = TrackedEntity::new(
            4,
            EntityKind::Player {
                uuid: [1u8; 16],
                name: "Alex".to_string(),
            },
            32 * 10,
            32 * 64,
            32 * -5,
            0.0,
            0.0,
            0.0,
        );
        let bb = e.bounding_box();
        let half = (0.6f32 / 2.0) as f64;
        assert_eq!(bb.min_x, 10.0 - half);
        assert_eq!(bb.max_x, 10.0 + half);
        assert_eq!(bb.min_y, 64.0);
        assert_eq!(bb.max_y, 64.0 + 1.8f32 as f64);
        assert_eq!(bb.min_z, -5.0 - half);
        assert_eq!(bb.max_z, -5.0 + half);
    }

    #[test]
    fn vanilla_limb_swing_smoothing_and_partial_tick_interpolation() {
        let mut e = TrackedEntity::new(
            10,
            EntityKind::Player {
                uuid: [3u8; 16],
                name: "Runner".to_string(),
            },
            0,
            0,
            0,
            0.0,
            0.0,
            0.0,
        );

        // Move horizontally 0.15 blocks per tick (3 ticks to +0.45 on +Z -> dx=0, dz=0.15 per tick).
        e.set_interp_target(0.0, 0.0, 0.45, 0.0, 0.0, 3);

        // Tick 1: f1 = min(0.15 * 4.0, 1.0) = 0.6; limb_swing_amount = 0 + (0.6 - 0) * 0.4 = 0.24
        e.tick();
        assert!((e.prev_limb_swing_amount - 0.0).abs() < 1e-6);
        assert!((e.limb_swing_amount - 0.24).abs() < 1e-6);
        assert!((e.limb_swing - 0.24).abs() < 1e-6);
        assert!((e.interpolated_limb_swing_amount(0.5) - 0.12).abs() < 1e-6);
        assert!((e.interpolated_limb_swing(0.5) - 0.12).abs() < 1e-6);
        assert!((e.interpolated_limb_swing_for_age(0.5, true) - 0.36).abs() < 1e-6);

        // Tick 2: f1 = 0.6; limb_swing_amount = 0.24 + (0.6 - 0.24) * 0.4 = 0.384
        e.tick();
        assert!((e.prev_limb_swing_amount - 0.24).abs() < 1e-6);
        assert!((e.limb_swing_amount - 0.384).abs() < 1e-6);
        assert!((e.limb_swing - 0.624).abs() < 1e-6);

        // Fast sprint step > 0.25 blocks/tick clamps f1 to 1.0
        e.set_interp_target(0.0, 0.0, 3.3, 0.0, 0.0, 3);
        e.tick();
        let expected = 0.384 + (1.0 - 0.384) * 0.4;
        assert!((e.limb_swing_amount - expected).abs() < 1e-5);

        // Hurt flash sets limb_swing_amount = 1.5, clamped to 1.0 during render interpolation
        e.trigger_hurt();
        assert_eq!(e.limb_swing_amount, 1.5);
        assert_eq!(e.interpolated_limb_swing_amount(1.0), 1.0);
    }

    #[test]
    fn shortest_arc_rotation_and_swing_progress_interpolation() {
        let mut e = TrackedEntity::new(11, EntityKind::Mob(54), 0, 0, 0, 175.0, -10.0, 175.0);
        e.set_interp_target(0.0, 0.0, 0.0, -175.0, 20.0, 1);
        e.tick();
        // S19PacketEntityHeadLook arriving between ticks sets head_yaw while prev_head_yaw stays 175.0
        e.head_yaw = -175.0;

        // Shortest arc from +175 to -175 is +10 deg, so midpoint is +180 (not 0)
        assert!((e.interpolated_yaw(0.5) - 180.0).abs() < 1e-4);
        assert!((e.interpolated_pitch(0.5) - 5.0).abs() < 1e-4);
        assert!((e.interpolated_head_yaw(0.5) - 180.0).abs() < 1e-4);

        // Verify vanilla smooth 0-tick swing ramp & wraparound on tick 7 (5/6 -> 0.0 interpolates to 1.0)
        e.trigger_swing();
        assert!(e.is_swinging);
        assert_eq!(e.swing_progress_int, -1);
        e.tick(); // tick 1 -> 0/6
        assert_eq!(e.swing_progress, 0.0);
        e.tick(); // tick 2 -> 1/6 (smooth ramp from 0.0 -> 1/6)
        assert!((e.prev_swing_progress - 0.0).abs() < 1e-6);
        assert!((e.swing_progress - 1.0 / 6.0).abs() < 1e-5);
        assert!((e.interpolated_swing_progress(0.5) - (0.5 / 6.0)).abs() < 1e-5);
        // Re-triggering early (swing_progress_int == 1 < 3) is ignored per vanilla swingItem()
        e.trigger_swing();
        assert_eq!(e.swing_progress_int, 1);
        for _ in 0..4 {
            e.tick(); // ticks 3..6 -> 2/6..5/6
        }
        assert!((e.swing_progress - 5.0 / 6.0).abs() < 1e-5);
        e.tick(); // tick 7 -> 0.0 with prev = 5/6
        assert_eq!(e.swing_progress, 0.0);
        assert!((e.prev_swing_progress - 5.0 / 6.0).abs() < 1e-5);
        assert!((e.interpolated_swing_progress(0.5) - (5.5 / 6.0)).abs() < 1e-5);
        assert!((e.interpolated_swing_progress(1.0) - 1.0).abs() < 1e-5);
    }

    #[test]
    fn all_vanilla_189_mob_and_object_dimensions_and_scaling() {
        // Exhaustive check of all 32 vanilla 1.8.9 mobs (EntityList.java 50..=120)
        let mobs: &[(u8, (f32, f32))] = &[
            (50, (0.6, 1.8)),
            (51, (0.6, 1.8)),
            (52, (1.4, 0.9)),
            (53, (3.6, 10.8)),
            (54, (0.6, 1.95)),
            (55, (0.51000005, 0.51000005)),
            (56, (4.0, 4.0)),
            (57, (0.6, 1.95)),
            (58, (0.6, 2.9)),
            (59, (0.7, 0.5)),
            (60, (0.4, 0.3)),
            (61, (0.6, 1.8)),
            (62, (0.51000005, 0.51000005)),
            (63, (16.0, 8.0)),
            (64, (0.9, 3.5)),
            (65, (0.5, 0.9)),
            (66, (0.6, 1.95)),
            (67, (0.4, 0.3)),
            (68, (0.85, 0.85)),
            (90, (0.9, 0.9)),
            (91, (0.9, 1.3)),
            (92, (0.9, 1.3)),
            (93, (0.4, 0.7)),
            (94, (0.95, 0.95)),
            (95, (0.6, 0.8)),
            (96, (0.9, 1.3)),
            (97, (0.7, 1.9)),
            (98, (0.6, 0.7)),
            (99, (1.4, 2.9)),
            (100, (1.4, 1.6)),
            (101, (0.6, 0.7)),
            (120, (0.6, 1.8)),
        ];
        for &(id, expected) in mobs {
            assert_eq!(default_dimensions(&EntityKind::Mob(id)), expected, "mob {id}");
        }

        // Exhaustive check of all 21 vanilla 1.8.9 object types (NetHandlerPlayClient 1..=90)
        let objects: &[(u8, (f32, f32))] = &[
            (1, (1.5, 0.6)),
            (2, (0.25, 0.25)),
            (10, (0.98, 0.7)),
            (50, (0.98, 0.98)),
            (51, (2.0, 2.0)),
            (60, (0.5, 0.5)),
            (61, (0.25, 0.25)),
            (62, (0.25, 0.25)),
            (63, (1.0, 1.0)),
            (64, (0.3125, 0.3125)),
            (65, (0.25, 0.25)),
            (66, (0.3125, 0.3125)),
            (70, (0.98, 0.98)),
            (71, (0.5, 0.5)),
            (72, (0.25, 0.25)),
            (73, (0.25, 0.25)),
            (75, (0.25, 0.25)),
            (76, (0.25, 0.25)),
            (77, (0.375, 0.5)),
            (78, (0.5, 1.975)),
            (90, (0.25, 0.25)),
        ];
        for &(id, expected) in objects {
            assert_eq!(
                default_dimensions(&EntityKind::Object(id)),
                expected,
                "object {id}"
            );
        }

        // Baby 0.5x scaling and Slime 0.51000005 * size scaling
        assert_eq!(scaled_dimensions(&EntityKind::Mob(54), true, None), (0.3, 0.975));
        assert_eq!(scaled_dimensions(&EntityKind::Mob(100), true, None), (0.7, 0.8));
        assert_eq!(
            scaled_dimensions(&EntityKind::Mob(55), false, Some(4)),
            (0.51000005 * 4.0, 0.51000005 * 4.0)
        );
        assert_eq!(
            scaled_dimensions(&EntityKind::Mob(62), false, Some(2)),
            (0.51000005 * 2.0, 0.51000005 * 2.0)
        );
    }

    #[test]
    fn projectile_and_item_velocity_gravity_drag_and_age_ticks() {
        // 1. Arrow (60): drag 0.99, gravity -0.05
        let mut arrow = TrackedEntity::new(1, EntityKind::Object(60), 0, 320, 0, 0.0, 0.0, 0.0);
        assert_eq!(arrow.object_data, 0);
        assert_eq!(arrow.held_item_id, 0);
        assert_eq!(arrow.age_ticks, 0);
        assert!(!arrow.is_baby);
        assert_eq!(arrow.custom_name, None);
        assert!(!arrow.custom_name_visible);

        arrow.vx = 1.0;
        arrow.vy = 0.5;
        arrow.vz = -0.5;
        arrow.tick();
        assert_eq!(arrow.age_ticks, 1);
        assert!((arrow.x - 1.0).abs() < 1e-12);
        assert!((arrow.y - 10.5).abs() < 1e-12);
        assert!((arrow.z - -0.5).abs() < 1e-12);
        assert!((arrow.vx - 0.99).abs() < 1e-12);
        assert!((arrow.vy - (0.5 * 0.99 - 0.05)).abs() < 1e-12);
        assert!((arrow.vz - -0.495).abs() < 1e-12);

        // Stuck on ground stops integrating
        arrow.on_ground = true;
        let stuck_pos = (arrow.x, arrow.y, arrow.z);
        arrow.tick();
        assert_eq!(arrow.age_ticks, 2);
        assert_eq!((arrow.x, arrow.y, arrow.z), stuck_pos);

        // 2. Snowball (61) / Egg (62) / EnderPearl (65): drag 0.99, gravity -0.03 (EntityThrowable)
        for obj_id in [61u8, 62, 65] {
            let mut proj =
                TrackedEntity::new(2, EntityKind::Object(obj_id), 0, 640, 0, 0.0, 0.0, 0.0);
            proj.vx = 0.8;
            proj.vy = 0.2;
            proj.vz = 0.0;
            proj.tick();
            assert!((proj.x - 0.8).abs() < 1e-12, "obj {obj_id}");
            assert!((proj.y - 20.2).abs() < 1e-12, "obj {obj_id}");
            assert!((proj.vx - 0.8 * 0.99).abs() < 1e-12, "obj {obj_id}");
            assert!(
                (proj.vy - (0.2 * 0.99 - 0.03)).abs() < 1e-12,
                "obj {obj_id}"
            );
        }

        // 2b. EntityPotion (73): drag 0.99, gravity -0.05 (EntityPotion.getGravityVelocity)
        let mut pot = TrackedEntity::new(20, EntityKind::Object(73), 0, 640, 0, 0.0, 0.0, 0.0);
        pot.vx = 0.5;
        pot.vy = 0.2;
        pot.tick();
        assert!((pot.x - 0.5).abs() < 1e-12);
        assert!((pot.y - 20.2).abs() < 1e-12);
        assert!((pot.vy - (0.2 * 0.99 - 0.05)).abs() < 1e-12);

        // 2c. EntityExpBottle (75): drag 0.99, gravity -0.07 (EntityExpBottle.getGravityVelocity)
        let mut xp_bottle = TrackedEntity::new(21, EntityKind::Object(75), 0, 640, 0, 0.0, 0.0, 0.0);
        xp_bottle.vx = 0.5;
        xp_bottle.vy = 0.2;
        xp_bottle.tick();
        assert!((xp_bottle.vy - (0.2 * 0.99 - 0.07)).abs() < 1e-12);

        // 2d. EntityEnderEye (72): 0.25x0.25, pure velocity integration (zero drag, zero gravity)
        let mut eye = TrackedEntity::new(22, EntityKind::Object(72), 0, 320, 0, 0.0, 0.0, 0.0);
        assert_eq!((eye.width, eye.height), (0.25, 0.25));
        eye.set_velocity(0.25, 0.08, -0.25);
        eye.tick();
        assert!((eye.x - 0.25).abs() < 1e-12);
        assert!((eye.y - 10.08).abs() < 1e-12);
        assert!((eye.z - -0.25).abs() < 1e-12);
        assert!((eye.vx - 0.25).abs() < 1e-12);
        assert!((eye.vy - 0.08).abs() < 1e-12);
        assert!((eye.vz - -0.25).abs() < 1e-12);

        // 2e. EntityFireworkRocket (76): vx/vz *= 1.15, vy += 0.04, then pos += v
        let mut fw = TrackedEntity::new(23, EntityKind::Object(76), 0, 320, 0, 0.0, 0.0, 0.0);
        fw.vx = 0.01;
        fw.vy = 0.05;
        fw.vz = 0.0;
        fw.tick();
        assert!((fw.vx - 0.0115).abs() < 1e-12);
        assert!((fw.vy - 0.09).abs() < 1e-12);
        assert!((fw.y - 10.09).abs() < 1e-12);

        // 2f. EntityFishHook (90): pos += v, vy -= 0.04F, v *= 0.92
        let mut hook = TrackedEntity::new(24, EntityKind::Object(90), 0, 640, 0, 0.0, 0.0, 0.0);
        hook.set_velocity(0.6, 0.3, 0.0);
        hook.tick();
        assert!((hook.x - 0.6).abs() < 1e-12);
        assert!((hook.y - 20.3).abs() < 1e-12);
        assert!((hook.vx - 0.6 * 0.92).abs() < 1e-12);
        assert!((hook.vy - (0.3 - 0.03999999910593033) * 0.92).abs() < 1e-12);

        // 3. Fireball (63): pos += v, v += accel, v *= 0.95 (EntityFireball.onUpdate)
        let mut fb = TrackedEntity::new(3, EntityKind::Object(63), 0, 320, 0, 0.0, 0.0, 0.0);
        fb.set_fireball_acceleration(1.0, 0.0, 0.0);
        assert!((fb.accel_x - 0.1).abs() < 1e-12);
        fb.vx = 0.5;
        fb.vy = 0.0;
        fb.vz = 0.0;
        fb.tick();
        assert!((fb.x - 0.5).abs() < 1e-12);
        assert!((fb.y - 10.0).abs() < 1e-12);
        assert!((fb.vx - (0.5 + 0.1) * 0.95).abs() < 1e-12);
        assert!((fb.vy - 0.0).abs() < 1e-12);

        // Invulnerable WitherSkull (66) uses 0.73 motion factor (EntityWitherSkull.getMotionFactor)
        let mut skull = TrackedEntity::new(25, EntityKind::Object(66), 0, 320, 0, 0.0, 0.0, 0.0);
        skull.wither_skull_invulnerable = true;
        skull.vx = 1.0;
        skull.tick();
        assert!((skull.vx - 0.73).abs() < 1e-12);

        // 4. Dropped Item (EntityItem.onUpdate): vy -= 0.03999999910593033, pos += v, v *= 0.98
        // Even with zero initial velocity, airborne items accelerate under gravity!
        let mut item = TrackedEntity::new(4, EntityKind::Item, 0, 320, 0, 0.0, 0.0, 0.0);
        item.tick();
        assert!((item.y - (10.0 - 0.03999999910593033)).abs() < 1e-12);
        assert!((item.vy - (-0.03999999910593033 * 0.9800000190734863)).abs() < 1e-12);
        item.y = 10.0;
        item.vx = 0.2;
        item.vy = 0.2;
        item.tick();
        let expected_vy_before_drag = 0.2 - 0.03999999910593033;
        assert!((item.x - 0.2).abs() < 1e-12);
        assert!((item.y - (10.0 + expected_vy_before_drag)).abs() < 1e-12);
        assert!((item.vx - 0.2 * 0.98).abs() < 1e-12);
        assert!((item.vy - expected_vy_before_drag * 0.9800000190734863).abs() < 1e-12);
        assert_eq!(item.age_ticks, 2);

        // Grounded item stays put
        item.on_ground = true;
        let grounded_y = item.y;
        item.tick();
        assert_eq!(item.y, grounded_y);
    }

    #[test]
    fn arrow_smooth_flight_teleport_and_ground_stick_never_snaps_back() {
        let mut arrow = TrackedEntity::new(60, EntityKind::Object(60), 0, 320, 0, 0.0, 0.0, 0.0);
        // Fire along +X/+Y (yaw = +90 deg, pitch > 0 in vanilla EntityArrow convention)
        arrow.set_velocity(2.0, 1.0, 0.0);
        assert!((arrow.yaw - 90.0).abs() < 1e-3);
        assert!(arrow.pitch > 20.0);

        // Client ticks integrate smoothly using velocity & gravity -0.05 without stalling
        arrow.tick();
        assert!((arrow.x - 2.0).abs() < 1e-9);
        assert!((arrow.y - 11.0).abs() < 1e-9);
        assert_eq!(arrow.interp_steps, 0);

        // Server S18 teleport updates exact pos/rot immediately (`interp_steps == 0`), keeping velocity active
        arrow.set_interp_target(2.0, 11.0, 0.0, arrow.yaw, arrow.pitch, VANILLA_INTERP_STEPS);
        assert_eq!(arrow.interp_steps, 0);
        let prev_x = arrow.x;
        arrow.tick();
        assert!(arrow.x > prev_x + 1.5, "arrow must continue integrating velocity after S18");

        // Stuck in block: S18(on_ground=true) + S12(0,0,0) preserves stuck yaw/pitch & halts motion
        let stuck_yaw = arrow.yaw;
        let stuck_pitch = arrow.pitch;
        arrow.on_ground = true;
        arrow.set_velocity(0.0, 0.0, 0.0);
        let stuck_pos = (arrow.x, arrow.y, arrow.z);
        arrow.tick();
        assert_eq!((arrow.x, arrow.y, arrow.z), stuck_pos);
        assert_eq!(arrow.yaw, stuck_yaw);
        assert_eq!(arrow.pitch, stuck_pitch);
    }

    #[test]
    fn wave_1c_zero_vel_gravity_ender_dragon_boat_interp_and_hanging_aabb() {
        // 1. Zero-velocity airborne projectiles/fireworks/fishhooks still accelerate under gravity/thrust
        for obj_id in [60u8, 61, 62, 65, 73, 75, 90] {
            let mut e = TrackedEntity::new(1, EntityKind::Object(obj_id), 0, 320, 0, 0.0, 0.0, 0.0);
            e.tick();
            assert!(e.vy < 0.0, "zero-vel airborne object {obj_id} must accelerate downward");
        }
        let mut fw = TrackedEntity::new(2, EntityKind::Object(76), 0, 320, 0, 0.0, 0.0, 0.0);
        fw.tick();
        assert!((fw.vy - 0.04).abs() < 1e-12, "zero-vel firework must thrust upward");

        // 2. EnderDragon (Mob 63) returns false for can_be_collided_with()
        let dragon = TrackedEntity::new(3, EntityKind::Mob(63), 0, 0, 0, 0.0, 0.0, 0.0);
        assert!(!dragon.can_be_collided_with());

        // 3. Boat set_interp_target ridden vs empty (EntityBoat.java:128-158)
        let mut boat = TrackedEntity::new(4, EntityKind::Object(1), 0, 0, 0, 0.0, 0.0, 0.0);
        // Empty (or remote-ridden): steps + 5
        boat.set_interp_target(0.5, 0.0, 0.0, 0.0, 0.0, 3);
        assert_eq!(boat.interp_steps, 8);
        // Locally ridden & dist_sq <= 1.0: ignored
        boat.is_ridden = true;
        boat.is_locally_ridden = true;
        boat.interp_steps = 0;
        boat.set_interp_target(0.5, 0.0, 0.0, 45.0, 0.0, 3);
        assert_eq!(boat.interp_steps, 0);
        // Locally ridden & dist_sq > 1.0: 3 steps
        boat.set_interp_target(2.0, 0.0, 0.0, 45.0, 0.0, 3);
        assert_eq!(boat.interp_steps, 3);
        assert_eq!(boat.target_x, 2.0);
        // Teleport while ridden snaps immediately and zeroes velocity
        boat.set_interp_target_ex(10.0, 5.0, 10.0, 90.0, 0.0, 3, true);
        assert_eq!(boat.interp_steps, 0);
        assert!((boat.x - 10.0).abs() < 1e-12);
    }

    #[test]
    fn riding_update_ridden_skips_interp_and_body_helper_and_decays_limb_swing() {
        let mut rider = TrackedEntity::new(10, EntityKind::Mob(51), 0, 0, 0, 10.0, 0.0, 80.0);
        rider.set_interp_target(10.0, 5.0, -4.0, 120.0, 30.0, 3);
        rider.vx = 0.5;
        rider.vy = 0.2;
        rider.vz = -0.3;
        rider.limb_swing_amount = 1.0;
        rider.render_yaw_offset = 45.0;
        rider.is_riding = true;
        rider.perform_hurt_animation();
        rider.trigger_swing();

        rider.tick();

        // Position, rotation, and interp_steps are untouched while riding; velocity is zeroed.
        assert_eq!((rider.x, rider.y, rider.z), (0.0, 0.0, 0.0));
        assert_eq!((rider.prev_x, rider.prev_y, rider.prev_z), (0.0, 0.0, 0.0));
        assert_eq!(rider.interp_steps, 3);
        assert_eq!(rider.yaw, 10.0);
        assert_eq!(rider.pitch, 0.0);
        assert_eq!((rider.vx, rider.vy, rider.vz), (0.0, 0.0, 0.0));
        // EntityBodyHelper did NOT overwrite render_yaw_offset
        assert_eq!(rider.render_yaw_offset, 45.0);
        // Limb swing decays smoothly toward 0 (1.0 + (0 - 1.0) * 0.4 = 0.6)
        assert!((rider.prev_limb_swing_amount - 1.0).abs() < 1e-6);
        assert!((rider.limb_swing_amount - 0.6).abs() < 1e-6);
        // Timers still advance
        assert_eq!(rider.age_ticks, 1);
        assert_eq!(rider.hurt_time, 9);
        assert_eq!(rider.swing_progress_int, 0);

        // sync_rider_body_yaw mirrors vehicle body yaw cleanly
        rider.sync_rider_body_yaw(135.0);
        assert_eq!(rider.render_yaw_offset, 135.0);
    }

    #[test]
    fn interp_wraps_yaw_and_pitch_mod_360_and_zeroes_sub_threshold_living_vel() {
        let mut mob = TrackedEntity::new(20, EntityKind::Mob(54), 0, 0, 0, 350.0, 355.0, 350.0);
        mob.set_interp_target(3.0, 0.0, 0.0, 20.0, 370.0, 3);
        // Set velocities below and above 0.005 while interp_steps > 0
        mob.vx = 0.004;
        mob.vy = -0.0049;
        mob.vz = 0.02;

        // Tick 1: yaw = (350 + 30/3) % 360 = 0.0; pitch = (355 + 15/3) % 360 = 0.0
        mob.tick();
        assert_eq!(mob.interp_steps, 2);
        assert!((mob.yaw - 0.0).abs() < 1e-4, "wrapped yaw: {}", mob.yaw);
        assert!((mob.pitch - 0.0).abs() < 1e-4, "wrapped pitch: {}", mob.pitch);
        // prev_yaw adjusted to -10.0 so partial-tick interpolation crosses 355° smoothly
        assert!((mob.interpolated_yaw(0.5) - -5.0).abs() < 1e-4);
        // Sub-0.005 living velocities zeroed even during interp_steps > 0; >= 0.005 kept un-decayed
        assert_eq!(mob.vx, 0.0);
        assert_eq!(mob.vy, 0.0);
        assert_eq!(mob.vz, 0.02);

        // Non-living projectile (EnderEye 72) is NOT zeroed at < 0.005
        let mut eye = TrackedEntity::new(21, EntityKind::Object(72), 0, 0, 0, 0.0, 0.0, 0.0);
        eye.vx = 0.002;
        eye.tick();
        assert_eq!(eye.vx, 0.002);
    }

    #[test]
    fn hurt_animation_s0b_vs_s19_and_mob_specific_yaw_and_bat_helpers() {
        // S0B(1) perform_hurt_animation sets hurt_time = 10 ONLY, preserving limb_swing_amount
        let mut z = TrackedEntity::new(30, EntityKind::Mob(54), 0, 0, 0, 0.0, 0.0, 0.0);
        z.limb_swing_amount = 0.2;
        z.perform_hurt_animation();
        assert_eq!(z.hurt_time, 10);
        assert!((z.limb_swing_amount - 0.2).abs() < 1e-6);

        // S19(2) trigger_hurt sets hurt_time = 10 AND limb_swing_amount = 1.5
        z.trigger_hurt();
        assert_eq!(z.hurt_time, 10);
        assert_eq!(z.limb_swing_amount, 1.5);

        // Silverfish (60), EnderDragon (63), Endermite (67) lock render_yaw_offset = yaw
        for mob_type in [60u8, 63, 67] {
            let mut m = TrackedEntity::new(31, EntityKind::Mob(mob_type), 0, 0, 0, 123.0, 0.0, 10.0);
            m.render_yaw_offset = 0.0;
            m.tick();
            assert_eq!(m.render_yaw_offset, 123.0, "mob {mob_type}");
        }

        // Squid (94) skips EntityBodyHelper and updates via apply_squid_yaw
        let mut squid = TrackedEntity::new(32, EntityKind::Mob(94), 0, 0, 0, 20.0, 0.0, 150.0);
        squid.render_yaw_offset = 20.0;
        for _ in 0..25 {
            squid.tick();
        }
        assert_eq!(squid.render_yaw_offset, 20.0, "Squid must skip EntityBodyHelper");
        squid.apply_squid_yaw(77.5);
        assert_eq!(squid.render_yaw_offset, 77.5);
        assert_eq!(squid.yaw, 77.5);

        // Bat (65): hanging snaps Y to floor(y) + 1.0 - height and zeroes velocity; flying damps vy *= 0.6
        let mut bat = TrackedEntity::new(33, EntityKind::Mob(65), 0, 32 * 64 + 10, 0, 0.0, 0.0, 0.0);
        bat.vx = 0.3;
        bat.vy = -0.5;
        bat.vz = 0.1;
        bat.tick_bat_client(false);
        assert!((bat.vy - (-0.5 * 0.6000000238418579)).abs() < 1e-12);
        bat.tick_bat_client(true);
        assert_eq!((bat.vx, bat.vy, bat.vz), (0.0, 0.0, 0.0));
        let expected_y = 64.0 + 1.0 - bat.height as f64;
        assert!((bat.y - expected_y).abs() < 1e-12);
        assert!((bat.target_y - expected_y).abs() < 1e-12);

        // Guardian target yaw lock
        let mut guardian = TrackedEntity::new(34, EntityKind::Mob(68), 0, 0, 0, 10.0, 0.0, 215.0);
        guardian.apply_guardian_target_yaw_lock();
        assert_eq!(guardian.yaw, 215.0);

        // Saddled ridden horse yaw/pitch sync (`EntityHorse.java:1013-1017`)
        let mut horse = TrackedEntity::new(35, EntityKind::Mob(100), 0, 0, 0, 0.0, 0.0, 0.0);
        horse.sync_ridden_horse_yaw(405.0, -40.0);
        assert!((horse.yaw - 45.0).abs() < 1e-5);
        assert!((horse.prev_yaw - 45.0).abs() < 1e-5);
        assert!((horse.render_yaw_offset - 45.0).abs() < 1e-5);
        assert!((horse.head_yaw - 45.0).abs() < 1e-5);
        assert!((horse.pitch - -20.0).abs() < 1e-5);
    }
}

