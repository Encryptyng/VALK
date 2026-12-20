//! Dropped-item movement, pickup delay and stack merging.

use super::{
    BlockPos, DamageSource, EntityAabb, EntityPhysicsWorld, JavaRandom, floor_double, move_simple_entity,
    push_out_of_blocks,
};

/// Dropped item bounding box width (`0.25F`).
pub const ITEM_WIDTH: f32 = 0.25;
/// Dropped item bounding box height (`0.25F`).
pub const ITEM_HEIGHT: f32 = 0.25;
/// Dropped item per-tick gravity (`0.04F` widened to `f64`).
pub const ITEM_GRAVITY: f64 = 0.03999999910593033;
/// Dropped item air horizontal drag (`0.98F`).
pub const ITEM_AIR_DRAG: f32 = 0.98;
/// Dropped item vertical drag (`0.98F` widened to `f64`).
pub const ITEM_VERTICAL_DRAG: f64 = 0.9800000190734863;
/// Dropped item ground vertical bounce multiplier (`-0.5`).
pub const ITEM_GROUND_BOUNCE: f64 = -0.5;
/// Default dropped item pickup delay (`EntityItem.setDefaultPickupDelay()` = `10` ticks).
pub const ITEM_DEFAULT_PICKUP_DELAY: i32 = 10;
/// Player-thrown item pickup delay (`EntityPlayer.dropItem()` = `40` ticks).
pub const ITEM_PLAYER_THROW_PICKUP_DELAY: i32 = 40;
/// Infinite pickup delay sentinel (`EntityItem.setInfinitePickupDelay()` = `32767`).
pub const ITEM_INFINITE_PICKUP_DELAY: i32 = 32767;
/// Dropped item despawn age (`6000` ticks = 5 minutes).
pub const ITEM_DESPAWN_AGE: i32 = 6000;
/// Creative despawn age (`EntityItem.setAgeToCreativeDespawnTime()` = `4800`).
pub const ITEM_CREATIVE_DESPAWN_AGE: i32 = 4800;
/// Never-despawn / never-age sentinel (`-32768`).
pub const ITEM_IMMORTAL_AGE: i32 = -32768;
/// Horizontal AABB expansion for item stack merging (`expand(0.5, 0.0, 0.5)`).
pub const ITEM_MERGE_EXPAND_XZ: f64 = 0.5;
/// Default dropped item health (`5`).
pub const ITEM_DEFAULT_HEALTH: i32 = 5;
/// Vanilla 1.8.9 item ID for Nether Star (`Items.nether_star`, explosion-immune).
pub const ITEM_ID_NETHER_STAR: i16 = 399;
/// Item stack payload carried by a [`DroppedItemEntity`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemStackData {
    /// Numeric item/block ID (`Item.getIdFromItem`).
    pub item_id: i16,
    /// Metadata / damage value (`ItemStack.getMetadata()`).
    pub metadata: i16,
    /// Whether this item distinguishes subtypes (`Item.getHasSubtypes()`).
    pub has_subtypes: bool,
    /// Current stack count.
    pub stack_size: i32,
    /// Maximum stack count (`ItemStack.getMaxStackSize()`, typically 64, 16, or 1).
    pub max_stack_size: i32,
    /// Optional serialized NBT tag compound for exact `combineItems` equality comparison.
    pub nbt_tag: Option<Vec<u8>>,
}

impl ItemStackData {
    /// Creates a standard stackable item (max stack 64, subtypes enabled, no NBT).
    pub fn new(item_id: i16, metadata: i16, stack_size: i32) -> Self {
        Self {
            item_id,
            metadata,
            has_subtypes: true,
            stack_size,
            max_stack_size: 64,
            nbt_tag: None,
        }
    }

    /// Creates an item stack with explicit `max_stack_size` and `has_subtypes`.
    pub fn with_limits(item_id: i16, metadata: i16, stack_size: i32, max_stack_size: i32, has_subtypes: bool) -> Self {
        Self {
            item_id,
            metadata,
            has_subtypes,
            stack_size,
            max_stack_size,
            nbt_tag: None,
        }
    }
}

/// Per-tick event flags returned by [`DroppedItemEntity::tick`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ItemTickResult {
    /// Whether the entity moved into a new integer block or hit the 25-tick merge cadence
    /// (`EntityItem.onUpdate` line 77), indicating the caller should invoke [`try_merge_items`].
    pub should_try_merge: bool,
    /// Whether the item bounced and fizzed in lava this tick.
    pub fizzed_in_lava: bool,
    /// Whether the item despawned (`age >= 6000`) or died this tick.
    pub despawned: bool,
}

/// Exact Minecraft 1.8.9 `net.minecraft.entity.item.EntityItem`.
#[derive(Debug, Clone)]
pub struct DroppedItemEntity {
    pub pos_x: f64,
    pub pos_y: f64,
    pub pos_z: f64,
    pub prev_pos_x: f64,
    pub prev_pos_y: f64,
    pub prev_pos_z: f64,
    pub bb: EntityAabb,
    pub motion_x: f64,
    pub motion_y: f64,
    pub motion_z: f64,
    pub rotation_yaw: f32,
    pub hover_start: f32,
    pub on_ground: bool,
    pub is_collided_horizontally: bool,
    pub is_collided_vertically: bool,
    pub is_collided: bool,
    pub no_clip: bool,
    pub in_water: bool,
    pub is_in_web: bool,
    pub age: i32,
    pub ticks_existed: u32,
    pub pickup_delay: i32,
    pub health: i32,
    pub is_dead: bool,
    pub first_update: bool,
    pub stack: ItemStackData,
    pub owner: Option<String>,
    pub thrower: Option<String>,
}

impl DroppedItemEntity {
    /// Spawns a dropped item matching `new EntityItem(World, x, y, z, stack)` with default
    /// `10`-tick pickup delay (`setDefaultPickupDelay`).
    pub fn new(x: f64, y: f64, z: f64, stack: ItemStackData, rng: &mut JavaRandom) -> Self {
        let hover_start = (rng.next_double() * std::f64::consts::PI * 2.0) as f32;
        let rotation_yaw = (rng.next_double() * 360.0) as f32;
        let motion_x = ((rng.next_double() * 0.20000000298023224 - 0.10000000149011612) as f32) as f64;
        let motion_y = 0.20000000298023224;
        let motion_z = ((rng.next_double() * 0.20000000298023224 - 0.10000000149011612) as f32) as f64;
        let bb = EntityAabb::for_entity(x, y, z, ITEM_WIDTH, ITEM_HEIGHT);
        Self {
            pos_x: x,
            pos_y: y,
            pos_z: z,
            prev_pos_x: x,
            prev_pos_y: y,
            prev_pos_z: z,
            bb,
            motion_x,
            motion_y,
            motion_z,
            rotation_yaw,
            hover_start,
            on_ground: false,
            is_collided_horizontally: false,
            is_collided_vertically: false,
            is_collided: false,
            no_clip: false,
            in_water: false,
            is_in_web: false,
            age: 0,
            ticks_existed: 0,
            pickup_delay: ITEM_DEFAULT_PICKUP_DELAY,
            health: ITEM_DEFAULT_HEALTH,
            is_dead: false,
            first_update: true,
            stack,
            owner: None,
            thrower: None,
        }
    }

    /// Creates a deterministic dropped item with zero initial velocity and default `10`-tick delay.
    pub fn new_stationary(x: f64, y: f64, z: f64, stack: ItemStackData) -> Self {
        let bb = EntityAabb::for_entity(x, y, z, ITEM_WIDTH, ITEM_HEIGHT);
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
            rotation_yaw: 0.0,
            hover_start: 0.0,
            on_ground: false,
            is_collided_horizontally: false,
            is_collided_vertically: false,
            is_collided: false,
            no_clip: false,
            in_water: false,
            is_in_web: false,
            age: 0,
            ticks_existed: 0,
            pickup_delay: ITEM_DEFAULT_PICKUP_DELAY,
            health: ITEM_DEFAULT_HEALTH,
            is_dead: false,
            first_update: true,
            stack,
            owner: None,
            thrower: None,
        }
    }

    /// Spawns a player-thrown item matching `EntityPlayer.dropItem(stack, dropAround, traceItem)`
    /// (`EntityPlayer.java` lines 610-647), setting `pickup_delay = 40`.
    #[allow(clippy::too_many_arguments)]
    pub fn from_player_throw(
        player_x: f64,
        player_y: f64,
        player_z: f64,
        eye_height: f32,
        yaw_deg: f32,
        pitch_deg: f32,
        stack: ItemStackData,
        drop_around: bool,
        thrower: Option<String>,
        rng: &mut JavaRandom,
    ) -> Self {
        let spawn_y = player_y - 0.30000001192092896 + eye_height as f64;
        let mut item = Self::new(player_x, spawn_y, player_z, stack, rng);
        item.pickup_delay = ITEM_PLAYER_THROW_PICKUP_DELAY;
        item.thrower = thrower;

        let pi_f32: f32 = 3.1415927_f32;
        if drop_around {
            let f = rng.next_float() * 0.5_f32;
            let f1 = rng.next_float() * pi_f32 * 2.0_f32;
            item.motion_x = (-(f1.sin()) * f) as f64;
            item.motion_z = (f1.cos() * f) as f64;
            item.motion_y = 0.20000000298023224;
        } else {
            let f2: f32 = 0.3_f32;
            let yaw_rad = yaw_deg / 180.0_f32 * pi_f32;
            let pitch_rad = pitch_deg / 180.0_f32 * pi_f32;
            item.motion_x = (-(yaw_rad.sin()) * pitch_rad.cos() * f2) as f64;
            item.motion_z = (yaw_rad.cos() * pitch_rad.cos() * f2) as f64;
            item.motion_y = (-(pitch_rad.sin()) * f2 + 0.1_f32) as f64;

            let f3 = rng.next_float() * pi_f32 * 2.0_f32;
            let f2_rand = 0.02_f32 * rng.next_float();
            item.motion_x += (f3 as f64).cos() * f2_rand as f64;
            item.motion_y += ((rng.next_float() - rng.next_float()) * 0.1_f32) as f64;
            item.motion_z += (f3 as f64).sin() * f2_rand as f64;
        }

        item
    }

    /// Sets entity position and rebuilds the `0.25 x 0.25` AABB.
    pub fn set_position(&mut self, x: f64, y: f64, z: f64) {
        self.pos_x = x;
        self.pos_y = y;
        self.pos_z = z;
        self.bb = EntityAabb::for_entity(x, y, z, ITEM_WIDTH, ITEM_HEIGHT);
    }

    /// `EntityItem.setDefaultPickupDelay()` (`10`).
    pub fn set_default_pickup_delay(&mut self) {
        self.pickup_delay = ITEM_DEFAULT_PICKUP_DELAY;
    }

    /// `EntityItem.setNoPickupDelay()` (`0`).
    pub fn set_no_pickup_delay(&mut self) {
        self.pickup_delay = 0;
    }

    /// `EntityItem.setInfinitePickupDelay()` (`32767`).
    pub fn set_infinite_pickup_delay(&mut self) {
        self.pickup_delay = ITEM_INFINITE_PICKUP_DELAY;
    }

    /// `EntityItem.setAgeToCreativeDespawnTime()` (`4800`).
    pub fn set_age_to_creative_despawn_time(&mut self) {
        self.age = ITEM_CREATIVE_DESPAWN_AGE;
    }

    /// `EntityItem.setNoDespawn()` (`age = -6000`).
    pub fn set_no_despawn(&mut self) {
        self.age = -6000;
    }

    /// `EntityItem.cannotPickup()`.
    #[inline]
    pub fn cannot_pickup(&self) -> bool {
        self.pickup_delay > 0
    }

    /// Exact pickup eligibility check from `EntityItem.onCollideWithPlayer` (lines 253-254).
    pub fn can_be_picked_up_by(&self, player_name: Option<&str>) -> bool {
        if self.is_dead || self.pickup_delay != 0 || self.stack.stack_size <= 0 {
            return false;
        }
        match self.owner.as_deref() {
            None => true,
            Some(owner) => (ITEM_DESPAWN_AGE - self.age) <= 200 || Some(owner) == player_name,
        }
    }

    /// Exact `EntityItem.attackEntityFrom` (lines 191-205).
    ///
    /// Nether stars are immune to explosions; other items start with 5 HP and die at `<= 0`.
    pub fn apply_damage(&mut self, source: &DamageSource, amount: f32) -> bool {
        if self.is_dead {
            return false;
        }
        if self.stack.item_id == ITEM_ID_NETHER_STAR && source.explosion {
            return false;
        }
        self.health = (self.health as f32 - amount) as i32;
        if self.health <= 0 {
            self.is_dead = true;
        }
        false
    }

    /// Exact `EntityItem.handleWaterMovement()` (`EntityItem.java:173-186`):
    /// checks `self.bb` directly (without the base `Entity` `-0.4` Y expand) and applies
    /// water current acceleration when submerged.
    pub fn handle_water_movement(&mut self, world: &impl EntityPhysicsWorld) -> bool {
        if world.is_in_water(self.bb) {
            if let Some(accel) = world.water_flow_acceleration(self.bb) {
                self.motion_x += accel.x;
                self.motion_y += accel.y;
                self.motion_z += accel.z;
            }
            self.in_water = true;
        } else {
            self.in_water = false;
        }
        self.in_water
    }

    /// Runs one tick of exact `EntityItem.onUpdate()` (`EntityItem.java` lines 61-118).
    pub fn tick(&mut self, world: &impl EntityPhysicsWorld, rng: &mut JavaRandom) -> ItemTickResult {
        let mut result = ItemTickResult::default();
        if self.is_dead || self.stack.stack_size <= 0 {
            self.is_dead = true;
            result.despawned = true;
            return result;
        }

        // super.onUpdate() -> Entity.onEntityUpdate(): increments ticksExisted and calls handleWaterMovement() (EntityItem.java:65)
        self.ticks_existed = self.ticks_existed.wrapping_add(1);
        self.handle_water_movement(world);

        // Line 66-68: decrement pickup delay unless infinite (32767)
        if self.pickup_delay > 0 && self.pickup_delay != ITEM_INFINITE_PICKUP_DELAY {
            self.pickup_delay -= 1;
        }

        // Line 70-73: previous position + gravity
        self.prev_pos_x = self.pos_x;
        self.prev_pos_y = self.pos_y;
        self.prev_pos_z = self.pos_z;
        self.motion_y -= ITEM_GRAVITY;

        // Line 74: pushOutOfBlocks -> sets noClip
        let mid_y = (self.bb.min_y + self.bb.max_y) / 2.0;
        self.no_clip = push_out_of_blocks(
            world,
            self.bb,
            self.pos_x,
            mid_y,
            self.pos_z,
            &mut self.motion_x,
            &mut self.motion_y,
            &mut self.motion_z,
            rng,
        );

        // Line 75: moveEntity
        let moved = move_simple_entity(
            world,
            self.bb,
            self.motion_x,
            self.motion_y,
            self.motion_z,
            self.no_clip,
            self.is_in_web,
        );
        self.pos_x = moved.pos_x;
        self.pos_y = moved.pos_y;
        self.pos_z = moved.pos_z;
        self.bb = moved.bb;
        self.motion_x = moved.motion_x;
        self.motion_y = moved.motion_y;
        self.motion_z = moved.motion_z;
        self.on_ground = moved.on_ground;
        self.is_collided_horizontally = moved.is_collided_horizontally;
        self.is_collided_vertically = moved.is_collided_vertically;
        self.is_collided = moved.is_collided;
        self.is_in_web = moved.is_in_web;

        // Line 76-88: block-change (Java int cast) or 25-tick periodic lava/merge check
        let moved_block = (self.prev_pos_x as i32) != (self.pos_x as i32)
            || (self.prev_pos_y as i32) != (self.pos_y as i32)
            || (self.prev_pos_z as i32) != (self.pos_z as i32);
        if moved_block || self.ticks_existed % 25 == 0 {
            let bpos = BlockPos::from_doubles(self.pos_x, self.pos_y, self.pos_z);
            if world.is_block_lava(bpos.x, bpos.y, bpos.z) {
                self.motion_y = 0.20000000298023224;
                self.motion_x = ((rng.next_float() - rng.next_float()) * 0.2_f32) as f64;
                self.motion_z = ((rng.next_float() - rng.next_float()) * 0.2_f32) as f64;
                result.fizzed_in_lava = true;
            }
            result.should_try_merge = true;
        }

        // Line 90-108: air/ground friction & ground vertical bounce
        let mut drag = ITEM_AIR_DRAG;
        if self.on_ground {
            let bx = floor_double(self.pos_x);
            let by = floor_double(self.bb.min_y) - 1;
            let bz = floor_double(self.pos_z);
            drag = world.block_slipperiness(bx, by, bz) * ITEM_AIR_DRAG;
        }

        self.motion_x *= drag as f64;
        self.motion_y *= ITEM_VERTICAL_DRAG;
        self.motion_z *= drag as f64;
        if self.on_ground {
            self.motion_y *= ITEM_GROUND_BOUNCE;
        }

        // Line 110-112: age increment
        if self.age != ITEM_IMMORTAL_AGE {
            self.age += 1;
        }

        // Line 114: handleWaterMovement
        self.handle_water_movement(world);

        // Line 115-117: 6000-tick despawn
        if self.age >= ITEM_DESPAWN_AGE {
            self.is_dead = true;
            result.despawned = true;
        }

        self.first_update = false;
        result
    }
}

/// Attempts to merge two dropped item entities using exact `EntityItem.combineItems`
/// (`EntityItem.java` lines 122-164).
///
/// The two items must intersect after expanding `a`'s AABB by `(0.5, 0.0, 0.5)`.
/// The larger stack absorbs the smaller stack (matching `if (other.stackSize < this.stackSize)`),
/// inheriting `max(pickup_delay)` and `min(age)`, while the absorbed item is marked `is_dead = true`.
#[cfg(test)]
fn combine_item_pair(a: &mut DroppedItemEntity, b: &mut DroppedItemEntity) -> bool {
    if !a.is_dead && !b.is_dead {
        if !a
            .bb
            .expand(ITEM_MERGE_EXPAND_XZ, 0.0, ITEM_MERGE_EXPAND_XZ)
            .intersects(&b.bb)
        {
            return false;
        }
        if a.pickup_delay == ITEM_INFINITE_PICKUP_DELAY || b.pickup_delay == ITEM_INFINITE_PICKUP_DELAY {
            return false;
        }
        if a.age == ITEM_IMMORTAL_AGE || b.age == ITEM_IMMORTAL_AGE {
            return false;
        }
        if a.stack.item_id != b.stack.item_id {
            return false;
        }
        if a.stack.nbt_tag != b.stack.nbt_tag {
            return false;
        }
        if (a.stack.has_subtypes || b.stack.has_subtypes) && a.stack.metadata != b.stack.metadata {
            return false;
        }

        // Larger stack absorbs smaller (`EntityItem.combineItems` line 146-156)
        let (survivor, absorbed) = if b.stack.stack_size < a.stack.stack_size {
            (a, b)
        } else {
            (b, a)
        };

        let combined = survivor.stack.stack_size + absorbed.stack.stack_size;
        if combined > survivor.stack.max_stack_size {
            return false;
        }

        survivor.stack.stack_size = combined;
        survivor.pickup_delay = survivor.pickup_delay.max(absorbed.pickup_delay);
        survivor.age = survivor.age.min(absorbed.age);
        absorbed.is_dead = true;
        true
    } else {
        false
    }
}

/// Scans a slice of dropped items and merges all eligible nearby stacks within `0.5` blocks
/// horizontally (`EntityItem.searchForOtherItemsNearby` + `combineItems`).
///
/// Returns the number of merges performed.
#[cfg(test)]
pub(super) fn try_merge_items(items: &mut [DroppedItemEntity]) -> usize {
    let mut merges = 0usize;
    let len = items.len();
    for i in 0..len {
        if items[i].is_dead {
            continue;
        }
        for j in (i + 1)..len {
            if items[i].is_dead {
                break;
            }
            if items[j].is_dead {
                continue;
            }
            let (left, right) = items.split_at_mut(j);
            if combine_item_pair(&mut left[i], &mut right[0]) {
                merges += 1;
            }
        }
    }
    merges
}
